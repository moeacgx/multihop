//! HTTP side of a visit. Every request that is not under `/admin` ends up here and is judged
//! by its Host header (all domains point at this one server):
//!
//! - `前缀.入口域名/短码` at a pooled entry host runs the jump engine, plans the whole chain with
//!   the page layer, and redirects to the first hop (or straight to the target when every layer
//!   was skipped).
//! - `/_hop/<token>/<n>` at a transit or exit host is hop `n` of a planned visit: a 0.5 second
//!   page, an immediate redirect, or the nested exit page.
//! - Everything else gets a Chinese page with the right status, never an empty 404.
//!
//! Behaviour is described in `docs/spec.md` and `docs/architecture.md`.

mod html;
mod visits;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use tokio::sync::Mutex;
use tower_http::trace::TraceLayer;

use crate::admin::handlers::AppState;
use crate::admin::AdminAuth;
use crate::core::{GlobalSwitches, JumpEngine, JumpResult};
use crate::page::{PageAction, PageLayer};
use crate::runtime::SharedCore;
use crate::storage::{DomainPool, Storage};

use html::{error_page, is_web_url, nested_page, stay_page, StayKind};
use visits::{Hop, VisitStore};

/// Path prefix of the hops of a planned visit
const HOP_PREFIX: &str = "_hop";

/// Get today's date string in YYYY-MM-DD format, adjusted by timezone offset hours.
/// UTC+8 means 8 hours ahead of UTC, so we add 8 hours to the current UTC time.
pub fn today_in_tz(tz_offset_hours: i32) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let adjusted_seconds = now + (tz_offset_hours as i64) * 3600;
    let days_since_epoch = adjusted_seconds / 86400;
    // Days since Unix epoch (1970-01-01) to YYYY-MM-DD
    // This is a simplified version; for correctness we'd use a date library
    // but for this use case, the formula works:
    let mut year = 1970;
    let mut days_left = days_since_epoch;
    loop {
        let days_in_year = if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
            366
        } else {
            365
        };
        if days_left < days_in_year {
            break;
        }
        days_left -= days_in_year;
        year += 1;
    }
    let is_leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_days = if is_leap {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    let mut month = 1;
    let mut day = days_left + 1;
    for &days_in_month in &month_days {
        if day <= days_in_month as i64 {
            break;
        }
        day -= days_in_month as i64;
        month += 1;
    }
    format!("{:04}-{:02}-{:02}", year, month, day)
}

/// How hop URLs are written: the scheme and port the visitor reaches this server on
#[derive(Debug, Clone)]
pub struct PublicConfig {
    pub scheme: String,
    pub port: Option<u16>,
}

impl PublicConfig {
    /// `MULTIHOP_PUBLIC_SCHEME` (`https` by default) and `MULTIHOP_PUBLIC_PORT` (none by
    /// default, so the scheme's standard port)
    pub fn from_env() -> Self {
        let scheme = match std::env::var("MULTIHOP_PUBLIC_SCHEME") {
            Ok(v) if v.eq_ignore_ascii_case("http") => "http".to_string(),
            Ok(v) if v.is_empty() || v.eq_ignore_ascii_case("https") => "https".to_string(),
            Ok(v) => {
                tracing::warn!(
                    "MULTIHOP_PUBLIC_SCHEME 的值 {:?} 无效，只能是 http 或 https，已改用 https",
                    v
                );
                "https".to_string()
            }
            Err(_) => "https".to_string(),
        };
        let port = match std::env::var("MULTIHOP_PUBLIC_PORT") {
            Ok(v) if !v.is_empty() => match v.parse::<u16>() {
                Ok(p) => Some(p),
                Err(_) => {
                    tracing::warn!("MULTIHOP_PUBLIC_PORT 的值 {:?} 无效，已忽略", v);
                    None
                }
            },
            _ => None,
        };
        Self { scheme, port }
    }

    /// The address a visitor opens for a short link: `协议://前缀.入口域名[:端口]/短码`. The
    /// admin shows this address, so it has to be written the way `entry_visit` reads it.
    pub fn entry_url(&self, entry_host: &str, short_code: &str) -> String {
        let port = self.port.map(|p| format!(":{}", p)).unwrap_or_default();
        format!("{}://{}{}/{}", self.scheme, entry_host, port, short_code)
    }

    fn hop_url(&self, hostname: &str, token: &str, index: usize) -> String {
        let port = self.port.map(|p| format!(":{}", p)).unwrap_or_default();
        format!(
            "{}://{}{}/{}/{}/{}",
            self.scheme, hostname, port, HOP_PREFIX, token, index
        )
    }
}

impl Default for PublicConfig {
    fn default() -> Self {
        Self {
            scheme: "https".to_string(),
            port: None,
        }
    }
}

/// State of the public (non-admin) side
#[derive(Clone)]
pub struct PublicState {
    pub storage: Arc<Mutex<Storage>>,
    pub visits: Arc<VisitStore>,
    pub config: Arc<PublicConfig>,
}

/// The whole HTTP application: the admin under `/admin`, the jump flow for everything else.
///
/// `storage` is the jump flow's own connection. The admin works through `core`, the same core
/// (and so the same plugin instances) the plugin timers of `runtime.rs` use. Both connections
/// point at one database file.
pub fn build_app(
    storage: Arc<Mutex<Storage>>,
    core: SharedCore,
    auth: AdminAuth,
    config: PublicConfig,
) -> Router {
    let config = Arc::new(config);
    let admin = crate::admin::create_admin_router(AppState::new(core, auth, config.clone()));
    let public = public_router(PublicState {
        storage,
        visits: Arc::new(VisitStore::new()),
        config,
    });
    admin.fallback_service(public)
}

pub fn public_router(state: PublicState) -> Router {
    Router::new()
        .fallback(public_handler)
        .with_state(state)
        .layer(TraceLayer::new_for_http())
}

/// What a request gets back
#[derive(Debug)]
enum Reply {
    Redirect(String),
    Html(StatusCode, String),
}

impl Reply {
    fn error(status: StatusCode, title: &str, message: &str) -> Self {
        Reply::Html(status, error_page(title, message))
    }

    fn not_found() -> Self {
        Self::error(
            StatusCode::NOT_FOUND,
            "页面不存在",
            "没有找到你要访问的页面，请检查地址是否正确。",
        )
    }
}

impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        let mut response = match self {
            Reply::Redirect(url) => match HeaderValue::from_bytes(url.as_bytes()) {
                Ok(location) => {
                    let mut r = StatusCode::FOUND.into_response();
                    r.headers_mut().insert(header::LOCATION, location);
                    r
                }
                Err(_) => (
                    StatusCode::BAD_GATEWAY,
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    error_page("目标链接无效", "跳转地址不合法，请联系管理员。"),
                )
                    .into_response(),
            },
            Reply::Html(status, body) => (
                status,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                body,
            )
                .into_response(),
        };
        // every visit draws its chain anew, so nothing here may be cached
        let headers = response.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        response
    }
}

/// Host of the request without port, lower case, without a trailing dot
fn request_host(headers: &HeaderMap, uri: &Uri) -> Option<String> {
    let raw = match headers.get(header::HOST) {
        Some(value) => value.to_str().ok()?.to_string(),
        None => uri.authority()?.as_str().to_string(),
    };
    let raw = raw.trim();
    let host = match raw.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        _ => raw,
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

async fn public_handler(
    State(state): State<PublicState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return Reply::error(
            StatusCode::METHOD_NOT_ALLOWED,
            "不支持的请求方式",
            "这个地址只能用浏览器直接打开。",
        )
        .into_response();
    }
    let Some(host) = request_host(&headers, &uri) else {
        return Reply::error(
            StatusCode::BAD_REQUEST,
            "请求无效",
            "请求里没有域名，无法判断要打开哪条链接。",
        )
        .into_response();
    };

    let segments: Vec<&str> = uri.path().split('/').filter(|s| !s.is_empty()).collect();
    let reply = match segments.as_slice() {
        [HOP_PREFIX, token, index] => hop_visit(&state.visits, &host, token, index),
        [code] => {
            let mut rng = StdRng::from_entropy();
            let (reply, visit_info) = {
                let storage = state.storage.lock().await;
                entry_visit(
                    &storage,
                    &state.visits,
                    &state.config,
                    &host,
                    code,
                    &mut rng,
                )
            };
            // Record the visit after releasing the lock to avoid blocking the response
            if let Some((url_id, entry_domain)) = visit_info {
                let tz_offset = std::env::var("MULTIHOP_TZ_OFFSET_HOURS")
                    .ok()
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(8);
                let day = today_in_tz(tz_offset);
                let mut storage = state.storage.lock().await;
                if let Err(e) = storage.record_visit(url_id, &entry_domain, &day) {
                    tracing::error!("记录访问统计失败：{}", e);
                }
            }
            reply
        }
        _ => not_found_for(&state, &host).await,
    };
    reply.into_response()
}

/// A path that is neither a short code nor a hop. Entry hosts and unknown hosts say so
/// differently, so an operator can tell a typo from a domain that is not set up.
async fn not_found_for(state: &PublicState, host: &str) -> Reply {
    let storage = state.storage.lock().await;
    if is_pooled_entry_host(&storage, host) {
        Reply::not_found()
    } else {
        host_not_in_pool()
    }
}

fn host_not_in_pool() -> Reply {
    Reply::error(
        StatusCode::NOT_FOUND,
        "域名未接入",
        "这个域名不在本服务的域名池里，或者还没有完成接入。",
    )
}

/// `前缀.根域名` where the root domain is a pooled entry domain and the prefix is the one its
/// operator set. Entry domains stay valid whatever colour they have: the dispatch switch only
/// governs drawing, and an entry is chosen, not drawn.
fn is_pooled_entry_host(storage: &Storage, host: &str) -> bool {
    let Some((prefix, root)) = host.split_once('.') else {
        return false;
    };
    match storage.get_domain(root) {
        Ok(record) => {
            record.pool == DomainPool::Entry
                && record.pooled
                && record
                    .prefix
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        }
        Err(_) => false,
    }
}

/// First step of a visit: `前缀.入口域名/短码`
/// Returns (Reply, Option<(url_id, entry_domain)>) for visit tracking on successful redirect
fn entry_visit<R: Rng>(
    storage: &Storage,
    visits: &VisitStore,
    config: &PublicConfig,
    host: &str,
    code: &str,
    rng: &mut R,
) -> (Reply, Option<(i64, String)>) {
    if !is_pooled_entry_host(storage, host) {
        return (host_not_in_pool(), None);
    }
    let url = match storage.get_url_by_entry_and_code(host, code) {
        Ok(url) => url,
        Err(_) => {
            return (
                Reply::error(
                    StatusCode::NOT_FOUND,
                    "链接不存在",
                    "这条短链不存在或已经被删除，请检查地址是否正确。",
                ),
                None,
            )
        }
    };
    if !is_web_url(&url.link) {
        return (
            Reply::error(
                StatusCode::BAD_GATEWAY,
                "目标链接无效",
                "这条短链的目标不是有效的网页地址，请联系管理员。",
            ),
            None,
        );
    }
    let switches = match storage.get_switches() {
        Ok(s) => GlobalSwitches {
            scheduling_enabled: s.dispatch,
            transit_page_enabled: s.transit_page,
            exit_page_enabled: s.exit_page,
        },
        Err(e) => {
            tracing::error!("读取全局开关失败：{}", e);
            return (internal_error(), None);
        }
    };

    let results = match JumpEngine::new().execute(host, code, storage, rng, switches) {
        Ok(results) => results,
        Err(e) => {
            tracing::error!("跳转引擎执行失败：{}", e);
            return (internal_error(), None);
        }
    };

    let hostnames: Vec<&str> = results
        .iter()
        .filter_map(|r| match r {
            JumpResult::Continue { hostname, .. } => Some(hostname.as_str()),
            JumpResult::OpenTarget { .. } => None,
        })
        .collect();

    // Extract entry domain from host (format: prefix.entry_domain)
    let entry_domain = match host.split_once('.') {
        Some((_, domain)) => domain.to_string(),
        None => {
            tracing::error!("无法从 host {} 提取入口域名", host);
            return (internal_error(), None);
        }
    };

    // every layer skipped: straight to the target
    if hostnames.is_empty() {
        let visit_info = url.id.map(|id| (id, entry_domain));
        return (Reply::Redirect(url.link), visit_info);
    }

    let token = VisitStore::new_token(rng);
    let actions = PageLayer::new().plan_actions(&results, url.exit_mode, &|index, hostname| {
        config.hop_url(hostname, &token, index)
    });
    if hostnames.len() != actions.len() {
        tracing::error!(
            "页面层动作数（{}）和跳转数（{}）对不上",
            actions.len(),
            hostnames.len()
        );
        return (internal_error(), None);
    }

    let first_url = config.hop_url(hostnames[0], &token, 0);
    let hops = hostnames
        .into_iter()
        .zip(actions)
        .map(|(hostname, action)| Hop {
            hostname: hostname.to_string(),
            action,
        })
        .collect();
    if !visits.insert(token, hops) {
        return (
            Reply::error(
                StatusCode::SERVICE_UNAVAILABLE,
                "访问人数过多",
                "现在的访问量太大，请稍后再试。",
            ),
            None,
        );
    }
    let visit_info = url.id.map(|id| (id, entry_domain));
    (Reply::Redirect(first_url), visit_info)
}

fn internal_error() -> Reply {
    Reply::error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "服务出错了",
        "跳转没有完成，请稍后重试。",
    )
}

/// One hop of a planned visit: `/_hop/<token>/<n>` at the hostname planned for hop `n`
fn hop_visit(visits: &VisitStore, host: &str, token: &str, index: &str) -> Reply {
    let expired = || {
        Reply::error(
            StatusCode::NOT_FOUND,
            "访问已过期",
            "这次跳转已经失效，请重新打开最初的短链。",
        )
    };
    let Ok(index) = index.parse::<usize>() else {
        return Reply::not_found();
    };
    let Some(hop) = visits.hop(token, index) else {
        return expired();
    };
    // a hop only answers on the hostname that was drawn for it
    if hop.hostname != host {
        return host_not_in_pool();
    }
    match hop.action {
        PageAction::ShowTransit { next_url, .. } => {
            Reply::Html(StatusCode::OK, stay_page(StayKind::Transit, &next_url))
        }
        PageAction::ShowExitThenJump { target_url, .. } => {
            if !is_web_url(&target_url) {
                return invalid_target();
            }
            Reply::Html(StatusCode::OK, stay_page(StayKind::Exit, &target_url))
        }
        PageAction::ShowExitThenNest { target_url, .. } => {
            if !is_web_url(&target_url) {
                return invalid_target();
            }
            Reply::Html(StatusCode::OK, nested_page(&target_url, true))
        }
        PageAction::Redirect { next_url } => Reply::Redirect(next_url),
        PageAction::NestImmediate { target_url, .. } => {
            if !is_web_url(&target_url) {
                return invalid_target();
            }
            Reply::Html(StatusCode::OK, nested_page(&target_url, false))
        }
    }
}

fn invalid_target() -> Reply {
    Reply::error(
        StatusCode::BAD_GATEWAY,
        "目标链接无效",
        "这条短链的目标不是有效的网页地址，请联系管理员。",
    )
}
