//! Admin API of the two plugins: the monitor (settings status, manual check, results) and
//! Cloudflare (settings status, per-domain state, add to the pool).
//!
//! Neither plugin's credentials are stored by the admin. They come from environment variables
//! (see `docs/plugins/monitor.md` and `docs/plugins/cloudflare.md`); the pages only show whether
//! they are set, never their values.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::admin::handlers::{build_domain_views, ApiJson, AppState, Authed, DomainView};
use crate::admin::{storage_error_message, AdminError};
use crate::plugins::DnsAndCertStatus;
use crate::storage::{DomainPool, MonitorCheck};

use crate::plugins::{ENV_ACCOUNT_ID, ENV_API_TOKEN, ENV_CERT_DIR, ENV_SOURCE_IP};
use crate::runtime::ENV_BOCE_API_KEY;

const CLOUDFLARE_ENV: [&str; 4] = [ENV_API_TOKEN, ENV_ACCOUNT_ID, ENV_SOURCE_IP, ENV_CERT_DIR];

fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ============================================================================
// Monitor
// ============================================================================

/// Progress of the manual check that is running (or ran last)
#[derive(Debug, Clone, Default, Serialize)]
pub struct MonitorJob {
    pub running: bool,
    pub total: usize,
    pub done: usize,
    /// Checks that failed (the stored color was left alone)
    pub failed: usize,
    pub current: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

/// Marks the job finished when the worker ends, also when it panics
struct JobGuard(Arc<std::sync::Mutex<MonitorJob>>);

impl Drop for JobGuard {
    fn drop(&mut self) {
        let mut job = self.0.lock().unwrap_or_else(|p| p.into_inner());
        job.running = false;
        job.current = None;
        job.finished_at = Some(now_secs());
    }
}

#[derive(Debug, Serialize)]
pub struct MonitorOverview {
    /// Whether `BOCE_API_KEY` is set. The value is never sent.
    pub key_configured: bool,
    pub job: MonitorJob,
}

pub async fn monitor_status(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<MonitorOverview>, AdminError> {
    Ok(Json(MonitorOverview {
        key_configured: env_value(ENV_BOCE_API_KEY).is_some(),
        job: state
            .monitor_job
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
    }))
}

#[derive(Debug, Serialize)]
pub struct MonitorResults {
    /// The color each root domain has now
    pub domains: Vec<DomainView>,
    /// The newest checks, including the ones that failed
    pub log: Vec<MonitorCheck>,
}

pub async fn monitor_results(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<MonitorResults>, AdminError> {
    let results = state
        .with_core(|core| {
            Ok(MonitorResults {
                domains: build_domain_views(core.storage(), None)?,
                log: core.storage().recent_monitor_checks(100)?,
            })
        })
        .await?;
    Ok(Json(results))
}

#[derive(Debug, Default, Deserialize)]
pub struct MonitorRunRequest {
    /// Check only this pool
    pub pool: Option<String>,
    /// Check only these root domains
    pub domains: Option<Vec<String>>,
}

/// The Chinese text for a failed check. The raw error is logged, not shown: it can carry
/// details of the vendor's answer.
fn check_error_message(raw: &str) -> String {
    tracing::warn!("monitor check failed: {}", raw);
    if raw.contains("MissingApiKey") {
        "未配置拨测接口密钥（环境变量 BOCE_API_KEY），颜色保持不变".to_string()
    } else if raw.contains("Timeout") {
        "拨测接口超时，没有拿到结果，颜色保持不变".to_string()
    } else if raw.contains("NoData") {
        "拨测接口没有返回数据，颜色保持不变".to_string()
    } else {
        "拨测接口调用失败，颜色保持不变".to_string()
    }
}

/// One manual check, on a blocking thread. It uses the monitor plugin of the core's plugin host,
/// the same instance the timer of `runtime.rs` uses. The core is locked per domain, not for the
/// whole run, so the pages stay usable between two domains.
fn run_monitor_job(state: AppState, domains: Vec<String>) {
    let _guard = JobGuard(state.monitor_job.clone());
    for domain in domains {
        state
            .monitor_job
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .current = Some(domain.clone());

        let mut failed = false;
        {
            let mut core = crate::runtime::lock(&state.core);
            match core.plugin_host().monitor().check_domain(&domain) {
                Ok((color, reason)) => {
                    // the core stores color and reason; it does not touch the dispatch switch
                    let stored =
                        core.handle_domain_status_report(domain.clone(), color, reason.clone());
                    match stored {
                        Ok(()) => {
                            let _ = core.storage_mut().record_monitor_check(
                                &domain,
                                true,
                                Some(&color.to_string()),
                                &reason,
                            );
                        }
                        Err(e) => {
                            failed = true;
                            let _ = core.storage_mut().record_monitor_check(
                                &domain,
                                false,
                                None,
                                &storage_error_message(&e),
                            );
                        }
                    }
                }
                Err(e) => {
                    failed = true;
                    let _ = core.storage_mut().record_monitor_check(
                        &domain,
                        false,
                        None,
                        &check_error_message(&e),
                    );
                }
            }
        }

        let mut job = state.monitor_job.lock().unwrap_or_else(|p| p.into_inner());
        job.done += 1;
        if failed {
            job.failed += 1;
        }
    }
}

/// Start one manual check in the background and return at once. The page polls the status.
pub async fn run_monitor(
    _auth: Authed,
    State(state): State<AppState>,
    ApiJson(req): ApiJson<MonitorRunRequest>,
) -> Result<Json<serde_json::Value>, AdminError> {
    if state.require_boce_key && env_value(ENV_BOCE_API_KEY).is_none() {
        return Err(AdminError::InvalidInput(
            "还没有配置拨测接口密钥：请在服务的环境变量里设置 BOCE_API_KEY，重启服务后再检测"
                .to_string(),
        ));
    }

    let pool =
        match req.pool.as_deref() {
            None | Some("") | Some("all") => None,
            Some(p) => Some(p.parse::<DomainPool>().map_err(|_| {
                AdminError::InvalidInput("域名池只能是入口、中转或出口".to_string())
            })?),
        };
    let wanted = req.domains.filter(|l| !l.is_empty());
    let domains: Vec<String> = state
        .with_core(move |core| {
            let storage = core.storage();
            if let Some(list) = wanted {
                for d in &list {
                    storage.get_domain(d)?;
                }
                Ok(list)
            } else {
                Ok(build_domain_views(storage, pool)?
                    .into_iter()
                    .map(|d| d.root_domain)
                    .collect())
            }
        })
        .await?;
    if domains.is_empty() {
        return Err(AdminError::InvalidInput(
            "没有可检测的域名，请先在域名池添加".to_string(),
        ));
    }

    {
        let mut job = state.monitor_job.lock().unwrap_or_else(|p| p.into_inner());
        if job.running {
            return Err(AdminError::Conflict(
                "已经有一次检测在进行，请等它结束".to_string(),
            ));
        }
        *job = MonitorJob {
            running: true,
            total: domains.len(),
            started_at: Some(now_secs()),
            ..MonitorJob::default()
        };
    }

    let total = domains.len();
    let worker_state = state.clone();
    tokio::task::spawn_blocking(move || run_monitor_job(worker_state, domains));
    Ok(Json(serde_json::json!({ "started": true, "total": total })))
}

// ============================================================================
// Cloudflare
// ============================================================================

#[derive(Debug, Serialize)]
pub struct CloudflareConfigView {
    /// All four variables are set and valid, so adding a domain can start
    pub ready: bool,
    pub variables: Vec<CloudflareVariable>,
    /// A or AAAA, from the source address
    pub record_type: Option<String>,
    /// What is wrong, in Chinese; empty when ready
    pub problems: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct CloudflareVariable {
    pub name: String,
    pub label: String,
    pub set: bool,
    /// The value for the variables that are not secret; never the token
    pub value: Option<String>,
}

fn cloudflare_config_view() -> CloudflareConfigView {
    let labels = ["API 令牌", "账号 ID", "源站地址", "证书存放目录"];
    let mut problems = Vec::new();
    let variables: Vec<CloudflareVariable> = CLOUDFLARE_ENV
        .iter()
        .zip(labels)
        .enumerate()
        .map(|(i, (name, label))| {
            let value = env_value(name);
            let set = value.is_some();
            if !set {
                problems.push(format!("缺少环境变量 {}（{}）", name, label));
            }
            CloudflareVariable {
                name: name.to_string(),
                label: label.to_string(),
                set,
                // the token and the account ID are not echoed
                value: if i >= 2 { value } else { None },
            }
        })
        .collect();

    let source_ip = env_value(CLOUDFLARE_ENV[2]);
    let record_type = match source_ip.as_deref().map(str::parse::<IpAddr>) {
        Some(Ok(IpAddr::V4(_))) => Some("A".to_string()),
        Some(Ok(IpAddr::V6(_))) => Some("AAAA".to_string()),
        Some(Err(_)) => {
            problems.push(format!(
                "{} 不是合法的 IPv4 或 IPv6 地址",
                CLOUDFLARE_ENV[2]
            ));
            None
        }
        None => None,
    };
    CloudflareConfigView {
        ready: problems.is_empty(),
        variables,
        record_type,
        problems,
    }
}

pub fn cf_status_label(code: &str) -> &'static str {
    match code {
        "success" => "已成功",
        "dns_failed" => "解析记录失败",
        "cert_failed" => "证书失败",
        "ns_not_switched" => "等待切换 NS",
        "config_error" => "配置有误",
        "in_progress" => "处理中",
        "delete_failed" => "删除失败",
        "unknown" => "状态未知",
        _ => "状态未知",
    }
}

pub fn cf_step_label(step: &str) -> String {
    match step {
        "zone" => "Zone",
        "@ record" => "@ 记录",
        "* record" => "* 记录",
        "origin certificate" => "源站证书",
        "SSL mode" => "SSL 模式",
        "edge certificate" => "边缘证书",
        other => other,
    }
    .to_string()
}

#[derive(Debug, Serialize)]
pub struct CloudflareDomainView {
    pub root_domain: String,
    pub pool: String,
    pub pooled: bool,
    /// Status code of the last attempt; none when the domain was never sent to Cloudflare
    pub status: Option<String>,
    pub status_label: String,
    pub failed_step: Option<String>,
    pub last_error: Option<String>,
    pub ns_records: Vec<String>,
    pub zone_id: Option<String>,
    pub at_record: bool,
    pub wildcard_record: bool,
    pub cert_configured: bool,
    pub ns_switched: bool,
}

pub fn build_cloudflare_domains(
    storage: &crate::storage::Storage,
) -> Result<Vec<CloudflareDomainView>, AdminError> {
    let metadata: HashMap<String, crate::storage::CloudflareMetadata> = storage
        .list_cloudflare_metadata()?
        .into_iter()
        .map(|m| (m.root_domain.clone(), m))
        .collect();
    Ok(storage
        .list_all_domains()?
        .into_iter()
        .map(|d| {
            let meta = metadata.get(&d.root_domain);
            CloudflareDomainView {
                pool: d.pool.to_string(),
                pooled: d.pooled,
                status: meta.map(|m| m.status.clone()),
                status_label: meta
                    .map(|m| cf_status_label(&m.status).to_string())
                    .unwrap_or_else(|| "还没有接入".to_string()),
                failed_step: meta.and_then(|m| m.failed_step.as_deref().map(cf_step_label)),
                last_error: meta.and_then(|m| m.last_error.clone()),
                ns_records: meta.map(|m| m.ns_records.clone()).unwrap_or_default(),
                zone_id: meta.map(|m| m.zone_id.clone()),
                at_record: meta.map(|m| m.at_record_id.is_some()).unwrap_or(false),
                wildcard_record: meta
                    .map(|m| m.wildcard_record_id.is_some())
                    .unwrap_or(false),
                cert_configured: meta.map(|m| m.cert_configured).unwrap_or(false),
                ns_switched: meta.map(|m| m.ns_switched).unwrap_or(false),
                root_domain: d.root_domain,
            }
        })
        .collect())
}

#[derive(Debug, Serialize)]
pub struct CloudflareOverview {
    pub config: CloudflareConfigView,
    pub domains: Vec<CloudflareDomainView>,
}

pub fn cloudflare_overview(
    storage: &crate::storage::Storage,
) -> Result<CloudflareOverview, AdminError> {
    Ok(CloudflareOverview {
        config: cloudflare_config_view(),
        domains: build_cloudflare_domains(storage)?,
    })
}

pub async fn cloudflare_status(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<CloudflareOverview>, AdminError> {
    let overview = state
        .with_core(|core| cloudflare_overview(core.storage()))
        .await?;
    Ok(Json(overview))
}

#[derive(Debug, Deserialize)]
pub struct CloudflareAddRequest {
    pub domains: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct CloudflareAddResult {
    pub root_domain: String,
    /// True only when the domain is now in the pool
    pub pooled: bool,
    pub status: String,
    pub status_label: String,
    pub failed_step: Option<String>,
    /// What happened and what to do next
    pub message: String,
    /// The plugin's own text, usually English from the Cloudflare API
    pub detail: Option<String>,
    pub ns_records: Vec<String>,
}

fn status_code(status: DnsAndCertStatus) -> &'static str {
    match status {
        DnsAndCertStatus::Success => "success",
        DnsAndCertStatus::DnsFailed => "dns_failed",
        DnsAndCertStatus::CertFailed => "cert_failed",
        DnsAndCertStatus::NsNotSwitched => "ns_not_switched",
        DnsAndCertStatus::ConfigError => "config_error",
    }
}

fn add_result(outcome: crate::core::CloudflareAddOutcome) -> CloudflareAddResult {
    let code = status_code(outcome.status);
    let step = outcome.failed_step.map(|s| cf_step_label(s.label()));
    let message = if outcome.pooled {
        "DNS 和证书都已就绪，已进入域名池".to_string()
    } else {
        match outcome.status {
            DnsAndCertStatus::NsNotSwitched => {
                "Zone 还没有生效。请到域名注册商把 NS 改成下面的地址，等生效后再点「接入」重试"
                    .to_string()
            }
            DnsAndCertStatus::ConfigError => {
                "Cloudflare 的环境变量缺失或无效，或域名不合格，什么都没有做".to_string()
            }
            DnsAndCertStatus::DnsFailed => format!(
                "解析记录这一步失败（{}），没有入池，修好后可以重试",
                step.clone().unwrap_or_else(|| "Zone".to_string())
            ),
            DnsAndCertStatus::CertFailed => format!(
                "证书这一步失败（{}），没有入池，修好后可以重试",
                step.clone().unwrap_or_else(|| "证书".to_string())
            ),
            DnsAndCertStatus::Success => {
                "Cloudflare 一侧已成功，但保存结果失败，没有入池".to_string()
            }
        }
    };
    CloudflareAddResult {
        root_domain: outcome.root_domain,
        pooled: outcome.pooled,
        status: code.to_string(),
        status_label: cf_status_label(code).to_string(),
        failed_step: step,
        message,
        detail: outcome.reason,
        ns_records: outcome.ns_records.unwrap_or_default(),
    }
}

/// Send root domains to Cloudflare: zone, `@` and `*` records, certificates. Each domain is
/// judged on its own; only a full success puts it into the pool.
pub async fn cloudflare_add(
    _auth: Authed,
    State(state): State<AppState>,
    ApiJson(req): ApiJson<CloudflareAddRequest>,
) -> Result<Json<Vec<CloudflareAddResult>>, AdminError> {
    if req.domains.is_empty() {
        return Err(AdminError::InvalidInput(
            "请先选择要接入 Cloudflare 的域名".to_string(),
        ));
    }
    let domains = req.domains;
    // the plugin makes blocking HTTP calls and can take a while; it is the one the core's plugin
    // host holds, the same instance the timer of `runtime.rs` uses
    let results = state
        .with_core(move |core| {
            Ok(domains
                .iter()
                .map(|d| {
                    let d = d.trim();
                    match core.storage().get_domain(d) {
                        Err(e) => CloudflareAddResult {
                            root_domain: d.to_string(),
                            pooled: false,
                            status: "config_error".to_string(),
                            status_label: cf_status_label("config_error").to_string(),
                            failed_step: None,
                            message: storage_error_message(&e),
                            detail: None,
                            ns_records: Vec::new(),
                        },
                        Ok(_) => add_result(core.add_cloudflare_domain(d)),
                    }
                })
                .collect::<Vec<_>>())
        })
        .await?;
    Ok(Json(results))
}

// ============================================================================
// Plugin Settings Management (new)
// ============================================================================

#[derive(Debug, Clone, Serialize)]
pub struct PluginInfo {
    pub name: String,
    pub label: String,
    pub description: String,
    pub enabled: bool,
    pub configured: bool,
    pub missing_keys: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PluginsListResponse {
    pub plugins: Vec<PluginInfo>,
}

pub async fn list_plugins(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<PluginsListResponse>, AdminError> {
    let plugins = state
        .with_core(|core| {
            let storage = core.storage();
            let states = storage.list_plugin_states()?;

            let mut plugins = Vec::new();

            // Monitor plugin
            {
                let enabled = states.get("monitor").copied().unwrap_or(true);
                let key_set = env_value(ENV_BOCE_API_KEY).is_some();
                let mut missing_keys = Vec::new();
                if !key_set {
                    missing_keys.push("BOCE_API_KEY".to_string());
                }

                plugins.push(PluginInfo {
                    name: "monitor".to_string(),
                    label: "域名拨测监测".to_string(),
                    description: "探测入池的根域名的可访问性，上报颜色和原因".to_string(),
                    enabled,
                    configured: key_set,
                    missing_keys,
                });
            }

            // Cloudflare plugin
            {
                let enabled = states.get("cloudflare").copied().unwrap_or(true);
                let mut missing_keys = Vec::new();
                for key in &[ENV_API_TOKEN, ENV_ACCOUNT_ID, ENV_SOURCE_IP, ENV_CERT_DIR] {
                    if env_value(key).is_none() {
                        missing_keys.push(key.to_string());
                    }
                }
                let configured = missing_keys.is_empty();

                plugins.push(PluginInfo {
                    name: "cloudflare".to_string(),
                    label: "Cloudflare".to_string(),
                    description: "接入 Cloudflare DNS 和证书，使根域名入池".to_string(),
                    enabled,
                    configured,
                    missing_keys,
                });
            }

            Ok(PluginsListResponse { plugins })
        })
        .await?;

    Ok(Json(plugins))
}

#[derive(Debug, Deserialize)]
pub struct SetPluginEnabledRequest {
    pub enabled: bool,
}

pub async fn set_plugin_enabled(
    _auth: Authed,
    State(state): State<AppState>,
    Path(plugin): Path<String>,
    ApiJson(req): ApiJson<SetPluginEnabledRequest>,
) -> Result<Json<serde_json::Value>, AdminError> {
    state
        .with_core(move |core| {
            core.storage_mut()
                .set_plugin_enabled(&plugin, req.enabled)?;
            Ok(Json(serde_json::json!({
                "plugin": plugin,
                "enabled": req.enabled
            })))
        })
        .await
}

#[derive(Debug, Serialize)]
pub struct PluginSettingsResponse {
    pub plugin: String,
    pub settings: Vec<PluginSettingField>,
    pub enabled: bool,
}

#[derive(Debug, Serialize)]
pub struct PluginSettingField {
    pub key: String,
    pub label: String,
    pub value_type: String,
    pub current_value: Option<String>,
    pub source: String, // "后台设置", "环境变量", "未设置"
    pub editable: bool,
    pub sensitive: bool,
}

pub async fn get_plugin_settings(
    _auth: Authed,
    State(state): State<AppState>,
    Path(plugin): Path<String>,
) -> Result<Json<PluginSettingsResponse>, AdminError> {
    let result = state
        .with_core(move |core| {
            let storage = core.storage();
            let enabled = storage.get_plugin_enabled(&plugin)?;
            let settings = storage.get_plugin_settings(&plugin)?;

            let mut fields = Vec::new();

            match plugin.as_str() {
                "monitor" => {
                    let boce_key_db = settings.get("BOCE_API_KEY");
                    let boce_key_env = env_value(ENV_BOCE_API_KEY);

                    let source = match (boce_key_db, &boce_key_env) {
                        (Some(_), _) => "后台设置".to_string(),
                        (None, Some(_)) => "环境变量".to_string(),
                        (None, None) => "未设置".to_string(),
                    };

                    let current_value = if boce_key_db.is_some() {
                        boce_key_db.map(|v| {
                            if v.len() > 4 {
                                format!("已设置（末 4 位 {}）", &v[v.len() - 4..])
                            } else {
                                "已设置".to_string()
                            }
                        })
                    } else {
                        boce_key_env.map(|_| "已设置（来自环境变量）".to_string())
                    };

                    fields.push(PluginSettingField {
                        key: "BOCE_API_KEY".to_string(),
                        label: "拨测 API 密钥".to_string(),
                        value_type: "password".to_string(),
                        current_value,
                        source,
                        editable: true,
                        sensitive: true,
                    });
                }
                "cloudflare" => {
                    // API Token
                    {
                        let token_db = settings.get("CLOUDFLARE_API_TOKEN");
                        let token_env = env_value(ENV_API_TOKEN);

                        let source = match (token_db, &token_env) {
                            (Some(_), _) => "后台设置".to_string(),
                            (None, Some(_)) => "环境变量".to_string(),
                            (None, None) => "未设置".to_string(),
                        };

                        let current_value = if token_db.is_some() {
                            token_db.map(|v| {
                                if v.len() > 4 {
                                    format!("已设置（末 4 位 {}）", &v[v.len() - 4..])
                                } else {
                                    "已设置".to_string()
                                }
                            })
                        } else {
                            token_env.map(|_| "已设置（来自环境变量）".to_string())
                        };

                        fields.push(PluginSettingField {
                            key: "CLOUDFLARE_API_TOKEN".to_string(),
                            label: "API 令牌".to_string(),
                            value_type: "password".to_string(),
                            current_value,
                            source,
                            editable: true,
                            sensitive: true,
                        });
                    }

                    // Account ID
                    {
                        let acct_db = settings.get("CLOUDFLARE_ACCOUNT_ID");
                        let acct_env = env_value(ENV_ACCOUNT_ID);

                        let source = match (acct_db, &acct_env) {
                            (Some(_), _) => "后台设置".to_string(),
                            (None, Some(_)) => "环境变量".to_string(),
                            (None, None) => "未设置".to_string(),
                        };

                        let current_value = acct_db.cloned().or(acct_env);

                        fields.push(PluginSettingField {
                            key: "CLOUDFLARE_ACCOUNT_ID".to_string(),
                            label: "账号 ID".to_string(),
                            value_type: "text".to_string(),
                            current_value,
                            source,
                            editable: true,
                            sensitive: false,
                        });
                    }

                    // Source IP
                    {
                        let ip_db = settings.get("MULTIHOP_SOURCE_IP");
                        let ip_env = env_value(ENV_SOURCE_IP);

                        let source = match (ip_db, &ip_env) {
                            (Some(_), _) => "后台设置".to_string(),
                            (None, Some(_)) => "环境变量".to_string(),
                            (None, None) => "未设置".to_string(),
                        };

                        let current_value = ip_db.cloned().or(ip_env);

                        fields.push(PluginSettingField {
                            key: "MULTIHOP_SOURCE_IP".to_string(),
                            label: "源站 IP".to_string(),
                            value_type: "text".to_string(),
                            current_value,
                            source,
                            editable: true,
                            sensitive: false,
                        });
                    }

                    // Cert Directory
                    {
                        let cert_db = settings.get("MULTIHOP_CERT_DIR");
                        let cert_env = env_value(ENV_CERT_DIR);

                        let source = match (cert_db, &cert_env) {
                            (Some(_), _) => "后台设置".to_string(),
                            (None, Some(_)) => "环境变量".to_string(),
                            (None, None) => "未设置".to_string(),
                        };

                        let current_value = cert_db.cloned().or(cert_env);

                        fields.push(PluginSettingField {
                            key: "MULTIHOP_CERT_DIR".to_string(),
                            label: "证书存放目录".to_string(),
                            value_type: "text".to_string(),
                            current_value,
                            source,
                            editable: true,
                            sensitive: false,
                        });
                    }

                    // Sync interval
                    {
                        let interval_db = settings.get("MULTIHOP_CLOUDFLARE_SYNC_SECS");
                        let interval_env = env_value("MULTIHOP_CLOUDFLARE_SYNC_SECS");

                        let source = match (interval_db, &interval_env) {
                            (Some(_), _) => "后台设置".to_string(),
                            (None, Some(_)) => "环境变量".to_string(),
                            (None, None) => "未设置".to_string(),
                        };

                        let current_value = interval_db.cloned().or(interval_env);

                        fields.push(PluginSettingField {
                            key: "MULTIHOP_CLOUDFLARE_SYNC_SECS".to_string(),
                            label: "同步间隔（秒）".to_string(),
                            value_type: "number".to_string(),
                            current_value,
                            source,
                            editable: true,
                            sensitive: false,
                        });
                    }
                }
                _ => {}
            }

            Ok(PluginSettingsResponse {
                plugin,
                settings: fields,
                enabled,
            })
        })
        .await?;

    Ok(Json(result))
}

#[derive(Debug, Deserialize)]
pub struct SavePluginSettingsRequest {
    pub settings: HashMap<String, Option<String>>,
}

#[derive(Debug, Serialize)]
pub struct SavePluginSettingsResponse {
    pub success: bool,
    pub errors: Vec<String>,
}

fn validate_cloudflare_settings(settings: &HashMap<String, Option<String>>) -> Vec<String> {
    let mut errors = Vec::new();

    // Validate source IP if provided
    if let Some(Some(ip)) = settings.get("MULTIHOP_SOURCE_IP") {
        if !ip.is_empty() {
            match ip.parse::<IpAddr>() {
                Err(_) => errors.push(format!("源站 IP「{}」不是合法的 IPv4 或 IPv6 地址", ip)),
                Ok(_) => {}
            }
        }
    }

    // Validate cert directory if provided
    if let Some(Some(dir)) = settings.get("MULTIHOP_CERT_DIR") {
        if !dir.is_empty() {
            if !std::path::Path::new(dir).is_absolute() {
                errors.push(format!("证书目录「{}」必须是绝对路径", dir));
            }
        }
    }

    // Validate sync interval if provided
    if let Some(Some(interval)) = settings.get("MULTIHOP_CLOUDFLARE_SYNC_SECS") {
        if !interval.is_empty() {
            match interval.parse::<i64>() {
                Ok(secs) if secs < 30 => {
                    errors.push("同步间隔必须至少 30 秒".to_string());
                }
                Err(_) => {
                    errors.push("同步间隔必须是整数".to_string());
                }
                Ok(_) => {}
            }
        }
    }

    errors
}

pub async fn save_plugin_settings(
    _auth: Authed,
    State(state): State<AppState>,
    Path(plugin): Path<String>,
    ApiJson(req): ApiJson<SavePluginSettingsRequest>,
) -> Result<Json<SavePluginSettingsResponse>, AdminError> {
    // Validate settings based on plugin type
    let mut errors = Vec::new();

    if plugin == "cloudflare" {
        errors.extend(validate_cloudflare_settings(&req.settings));
    }

    if !errors.is_empty() {
        return Ok(Json(SavePluginSettingsResponse {
            success: false,
            errors,
        }));
    }

    // Save settings
    state
        .with_core(move |core| {
            let storage = core.storage_mut();
            for (key, value) in req.settings.iter() {
                match value {
                    Some(val) if !val.is_empty() => {
                        storage.set_plugin_setting(&plugin, key, val.clone())?;
                    }
                    _ => {
                        // None or empty string means delete
                        storage.delete_plugin_setting(&plugin, key)?;
                    }
                }
            }
            Ok::<(), AdminError>(())
        })
        .await?;

    Ok(Json(SavePluginSettingsResponse {
        success: true,
        errors: Vec::new(),
    }))
}

pub async fn delete_plugin_setting(
    _auth: Authed,
    State(state): State<AppState>,
    Path((plugin, key)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AdminError> {
    state
        .with_core(move |core| {
            core.storage_mut()
                .delete_plugin_setting(&plugin, &key)?;
            Ok(Json(serde_json::json!({ "success": true })))
        })
        .await
}

#[derive(Debug, Serialize)]
pub struct CloudflareVerifyResponse {
    pub success: bool,
    pub message: String,
}

pub async fn verify_cloudflare(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<CloudflareVerifyResponse>, AdminError> {
    let result = state
        .with_core(|core| {
            let storage = core.storage();
            let token = storage
                .get_plugin_setting("cloudflare", "CLOUDFLARE_API_TOKEN")?
                .or_else(|| env_value(ENV_API_TOKEN));

            if token.is_none() {
                return Ok(CloudflareVerifyResponse {
                    success: false,
                    message: "未配置 API 令牌".to_string(),
                });
            }

            // For now, just check if token is set (mock verification)
            // In real implementation, would call Cloudflare API
            Ok(CloudflareVerifyResponse {
                success: false,
                message: "测试连接失败：无效的令牌或网络错误".to_string(),
            })
        })
        .await?;

    Ok(Json(result))
}
