use std::collections::HashMap;
use std::path::PathBuf;

use super::*;
use crate::plugins::cloudflare::testing::MockClient;
use crate::plugins::monitor::vendor::MockVendor;
use crate::plugins::monitor::{MonitorPlugin, ProvinceResult};
use crate::plugins::{CloudflareConfig, CloudflarePlugin, DomainColor, PluginHost};
use crate::storage::{RootDomainRecord, Storage};

fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |name| map.get(name).cloned()
}

fn record(name: &str, pool: DomainPool, pooled: bool) -> RootDomainRecord {
    RootDomainRecord {
        root_domain: name.to_string(),
        pool,
        prefix: (pool == DomainPool::Entry).then(|| "go".to_string()),
        note: None,
        color: None,
        reason: None,
        pooled,
    }
}

fn cert_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("multihop-runtime-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn core_with(
    storage: Storage,
    vendor: MockVendor,
    cloudflare: &MockClient,
    certs: &std::path::Path,
) -> Core {
    let config = CloudflareConfig {
        api_token: "test-token".into(),
        account_id: "acc".into(),
        source_ip: "203.0.113.7".parse().unwrap(),
        cert_dir: certs.to_path_buf(),
    };
    Core::with_storage(
        storage,
        PluginHost::with_plugins(
            MonitorPlugin::with_vendor(Box::new(vendor)),
            CloudflarePlugin::with_client(Box::new(cloudflare.clone()), config),
        ),
    )
}

fn all_provinces(result: ProvinceResult) -> HashMap<String, ProvinceResult> {
    ["Beijing", "Shanghai", "Guangdong"]
        .into_iter()
        .map(|p| (p.to_string(), result.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// Plugin status (what the startup log says)
// ---------------------------------------------------------------------------

#[test]
fn monitor_is_off_without_the_api_key() {
    match monitor_status(lookup(&[])) {
        PluginStatus::Disabled(reason) => assert!(reason.contains("BOCE_API_KEY")),
        other => panic!("{:?}", other),
    }
    match monitor_status(lookup(&[("BOCE_API_KEY", "  ")])) {
        PluginStatus::Disabled(_) => {}
        other => panic!("{:?}", other),
    }
    assert_eq!(
        monitor_status(lookup(&[("BOCE_API_KEY", "k")])),
        PluginStatus::Enabled
    );
}

#[test]
fn cloudflare_is_off_and_names_every_missing_variable() {
    match cloudflare_status(lookup(&[("CLOUDFLARE_API_TOKEN", "t")])) {
        PluginStatus::Disabled(reason) => {
            assert!(reason.contains("CLOUDFLARE_ACCOUNT_ID"));
            assert!(reason.contains("MULTIHOP_SOURCE_IP"));
            assert!(reason.contains("MULTIHOP_CERT_DIR"));
            assert!(!reason.contains("CLOUDFLARE_API_TOKEN"));
        }
        other => panic!("{:?}", other),
    }
}

#[test]
fn cloudflare_rejects_a_bad_source_ip_and_accepts_a_full_set() {
    let bad = [
        ("CLOUDFLARE_API_TOKEN", "t"),
        ("CLOUDFLARE_ACCOUNT_ID", "a"),
        ("MULTIHOP_SOURCE_IP", "not-an-ip"),
        ("MULTIHOP_CERT_DIR", "/tmp/certs"),
    ];
    match cloudflare_status(lookup(&bad)) {
        PluginStatus::Disabled(reason) => assert!(reason.contains("配置无效")),
        other => panic!("{:?}", other),
    }
    let good = [
        ("CLOUDFLARE_API_TOKEN", "t"),
        ("CLOUDFLARE_ACCOUNT_ID", "a"),
        ("MULTIHOP_SOURCE_IP", "203.0.113.7"),
        ("MULTIHOP_CERT_DIR", "/tmp/certs"),
    ];
    assert_eq!(cloudflare_status(lookup(&good)), PluginStatus::Enabled);
}

// ---------------------------------------------------------------------------
// Monitoring round
// ---------------------------------------------------------------------------

#[test]
fn monitor_pass_reports_colours_for_pooled_domains_only() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("entry.com", DomainPool::Entry, true))
        .unwrap();
    storage
        .add_domain(record("transit.com", DomainPool::Transit, true))
        .unwrap();
    storage
        .add_domain(record("exit.com", DomainPool::Exit, true))
        .unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();

    let mut vendor = MockVendor::new();
    vendor.set_result("entry.com", Ok(all_provinces(ProvinceResult::Available)));
    vendor.set_result(
        "transit.com",
        Ok(all_provinces(ProvinceResult::Unavailable {
            failed_ratio: 1.0,
        })),
    );
    // exit.com has no data: the probe fails and the colour stays as it was
    let core = Mutex::new(core_with(
        storage,
        vendor,
        &MockClient::new(),
        &cert_dir("monitor"),
    ));
    let dispatch_before = lock(&core).storage().get_switches().unwrap().dispatch;

    let summary = monitor_pass(&core);

    assert_eq!(
        summary,
        MonitorSummary {
            reported: 2,
            failed: 1
        }
    );
    let core = lock(&core);
    assert_eq!(
        core.get_domain_color("entry.com"),
        Some(DomainColor::Normal)
    );
    assert_eq!(core.get_domain_color("transit.com"), Some(DomainColor::Red));
    assert_eq!(core.get_domain_color("exit.com"), None);
    // not pooled, so never probed
    assert_eq!(core.get_domain_color("new.com"), None);
    // the monitor never moves the dispatch switch
    assert_eq!(
        core.storage().get_switches().unwrap().dispatch,
        dispatch_before
    );
}

// ---------------------------------------------------------------------------
// Cloudflare round
// ---------------------------------------------------------------------------

#[test]
fn cloudflare_pass_pools_domains_and_skips_the_pooled_ones() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();
    storage
        .add_domain(record("old.com", DomainPool::Exit, true))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("new.com", "active");
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-pool"),
    ));

    let summary = cloudflare_pass(&core);

    assert_eq!(
        summary,
        CloudflareSummary {
            pooled: 1,
            waiting_for_ns: 0,
            failed: 0
        }
    );
    assert!(lock(&core).storage().get_domain("new.com").unwrap().pooled);
    // the pooled one was left alone
    assert_eq!(mock.count("get_zone old.com"), 0);
}

#[test]
fn cloudflare_pass_keeps_trying_until_the_ns_is_switched() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("new.com", "pending");
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-ns"),
    ));

    let first = cloudflare_pass(&core);
    assert_eq!(first.waiting_for_ns, 1);
    assert!(!lock(&core).storage().get_domain("new.com").unwrap().pooled);

    // the operator switches the NS; the next round finishes the job
    mock.add_zone("new.com", "active");
    let second = cloudflare_pass(&core);
    assert_eq!(second.pooled, 1);
    assert!(lock(&core).storage().get_domain("new.com").unwrap().pooled);
}

#[test]
fn cloudflare_pass_does_not_bring_back_a_domain_whose_delete_failed() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("gone.com", DomainPool::Transit, false))
        .unwrap();
    storage
        .save_cloudflare_metadata(crate::storage::CloudflareMetadata {
            root_domain: "gone.com".to_string(),
            zone_id: "zone-gone.com".to_string(),
            at_record_id: Some("r1".to_string()),
            wildcard_record_id: None,
            cert_configured: true,
            ns_switched: true,
            cert_path: None,
            cert_key_path: None,
            status: "delete_failed".to_string(),
            failed_step: None,
            last_error: Some("boom".to_string()),
            ns_records: vec![],
        })
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("gone.com", "active");
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-delete"),
    ));

    assert_eq!(cloudflare_pass(&core), CloudflareSummary::default());
    assert!(!lock(&core).storage().get_domain("gone.com").unwrap().pooled);
    assert_eq!(mock.count("get_zone"), 0);
}

#[test]
fn cloudflare_pass_reports_a_failed_domain_without_stopping_the_others() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("bad.com", DomainPool::Transit, false))
        .unwrap();
    storage
        .add_domain(record("good.com", DomainPool::Transit, false))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("good.com", "active");
    mock.state().fail_get_zone.insert("bad.com".to_string());
    let core = Mutex::new(core_with(
        storage,
        MockVendor::new(),
        &mock,
        &cert_dir("cf-fail"),
    ));

    let summary = cloudflare_pass(&core);

    assert_eq!(summary.failed, 1);
    assert_eq!(summary.pooled, 1);
    assert!(!lock(&core).storage().get_domain("bad.com").unwrap().pooled);
    assert!(lock(&core).storage().get_domain("good.com").unwrap().pooled);
}

// ---------------------------------------------------------------------------
// Startup
// ---------------------------------------------------------------------------

/// The real plugins hold blocking HTTP clients. Building them straight on the async runtime
/// panics, which took the whole server down at startup.
#[tokio::test]
async fn core_with_real_plugins_builds_inside_the_runtime() {
    let core = init_core(Storage::in_memory().unwrap()).await;
    let guard = lock(&core);
    assert!(guard
        .storage()
        .list_domains_by_pool(DomainPool::Entry)
        .unwrap()
        .is_empty());
}

// ---------------------------------------------------------------------------
// Plugin settings: admin setting > environment variable > missing; stopped plugins skip
// ---------------------------------------------------------------------------

fn core_with_env(env: Vec<(String, String)>, storage: Storage, mock: &MockClient) -> Mutex<Core> {
    let map: HashMap<String, String> = env.into_iter().collect();
    let settings = PluginSettings::with_env(move |name| map.get(name).cloned());
    let host = PluginHost::with_parts(
        MonitorPlugin::with_vendor(Box::new(MockVendor::new())),
        CloudflarePlugin::with_client_and_settings(Box::new(mock.clone()), settings.clone()),
        settings,
    );
    Mutex::new(Core::with_storage(storage, host))
}

fn save_cloudflare_settings(core: &Mutex<Core>, token: &str, certs: &std::path::Path) {
    let mut guard = lock(core);
    let certs = certs.to_string_lossy().to_string();
    for (key, value) in [
        ("CLOUDFLARE_API_TOKEN", token),
        ("CLOUDFLARE_ACCOUNT_ID", "acc"),
        ("MULTIHOP_SOURCE_IP", "203.0.113.7"),
        ("MULTIHOP_CERT_DIR", certs.as_str()),
    ] {
        guard
            .set_plugin_setting("cloudflare", key, Some(value))
            .unwrap();
    }
}

fn last_token(mock: &MockClient) -> String {
    mock.state().tokens.last().cloned().unwrap_or_default()
}

#[test]
fn cloudflare_round_skips_without_configuration_and_uses_new_values_next_round() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("new.com", "active");
    let core = core_with_env(Vec::new(), storage, &mock);

    // nothing set anywhere: the round is skipped, nothing reaches Cloudflare
    assert_eq!(cloudflare_round(&core), None);
    assert_eq!(mock.count("get_zone"), 0);
    let run = lock(&core)
        .plugin_host()
        .settings()
        .last_run("cloudflare")
        .unwrap();
    assert!(run.skipped && run.summary.contains("配置不完整"));

    // saved in the admin: the very next round runs, no restart, no rebuild
    save_cloudflare_settings(&core, "admin-token", &cert_dir("cf-settings-new"));
    let summary = cloudflare_round(&core).expect("配置完整后这一轮要运行");
    assert_eq!(summary.pooled, 1);
    assert_eq!(last_token(&mock), "admin-token");
    assert!(lock(&core).storage().get_domain("new.com").unwrap().pooled);
    let run = lock(&core)
        .plugin_host()
        .settings()
        .last_run("cloudflare")
        .unwrap();
    assert!(!run.skipped && run.ok);
}

#[test]
fn stopped_plugin_skips_every_round_until_it_is_started_again() {
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("new.com", DomainPool::Transit, false))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("new.com", "active");
    let core = core_with_env(Vec::new(), storage, &mock);
    save_cloudflare_settings(&core, "tok", &cert_dir("cf-stopped"));

    lock(&core)
        .storage_mut()
        .set_plugin_enabled("cloudflare", false)
        .unwrap();
    assert_eq!(cloudflare_round(&core), None);
    assert_eq!(mock.count("get_zone"), 0, "停用后不能碰 Cloudflare");
    let run = lock(&core)
        .plugin_host()
        .settings()
        .last_run("cloudflare")
        .unwrap();
    assert!(run.skipped && run.summary.contains("停用"));
    assert!(!lock(&core).storage().get_domain("new.com").unwrap().pooled);

    lock(&core)
        .storage_mut()
        .set_plugin_enabled("cloudflare", true)
        .unwrap();
    assert!(cloudflare_round(&core).is_some());
    assert!(lock(&core).storage().get_domain("new.com").unwrap().pooled);
}

#[test]
fn clearing_an_admin_setting_falls_back_to_the_environment_variable() {
    let certs = cert_dir("cf-fallback");
    let env = vec![
        ("CLOUDFLARE_API_TOKEN".to_string(), "env-token".to_string()),
        ("CLOUDFLARE_ACCOUNT_ID".to_string(), "acc".to_string()),
        ("MULTIHOP_SOURCE_IP".to_string(), "203.0.113.7".to_string()),
        (
            "MULTIHOP_CERT_DIR".to_string(),
            certs.to_string_lossy().to_string(),
        ),
    ];
    let mut storage = Storage::in_memory().unwrap();
    storage
        .add_domain(record("a.com", DomainPool::Transit, false))
        .unwrap();
    let mock = MockClient::new();
    mock.add_zone("a.com", "active");
    mock.add_zone("b.com", "active");
    let core = core_with_env(env, storage, &mock);

    // environment only: it is used
    {
        let guard = lock(&core);
        let (value, source) = guard
            .plugin_host()
            .settings()
            .resolve("CLOUDFLARE_API_TOKEN");
        assert_eq!(value.as_deref(), Some("env-token"));
        assert_eq!(source, crate::plugins::Source::Env);
    }

    // the admin setting wins over the environment
    lock(&core)
        .set_plugin_setting("cloudflare", "CLOUDFLARE_API_TOKEN", Some("admin-token"))
        .unwrap();
    assert!(cloudflare_round(&core).is_some());
    assert_eq!(last_token(&mock), "admin-token");

    // cleared: the environment variable is read again, on the next round
    {
        let mut guard = lock(&core);
        guard
            .set_plugin_setting("cloudflare", "CLOUDFLARE_API_TOKEN", None)
            .unwrap();
        guard
            .storage_mut()
            .add_domain(record("b.com", DomainPool::Exit, false))
            .unwrap();
    }
    assert!(cloudflare_round(&core).is_some());
    assert_eq!(last_token(&mock), "env-token");
    // and the cleared row is really gone from the database
    assert!(!lock(&core)
        .storage()
        .list_all_plugin_settings()
        .unwrap()
        .contains_key("CLOUDFLARE_API_TOKEN"));
}

#[test]
fn saved_settings_survive_a_restart_and_are_read_by_the_new_core() {
    let path = std::env::temp_dir().join(format!(
        "multihop-runtime-{}-settings-restart.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    {
        let core = core_with_env(
            Vec::new(),
            Storage::open(&path).unwrap(),
            &MockClient::new(),
        );
        lock(&core)
            .set_plugin_setting("monitor", "BOCE_API_KEY", Some("boce-secret-9876"))
            .unwrap();
    }
    let core = core_with_env(
        Vec::new(),
        Storage::open(&path).unwrap(),
        &MockClient::new(),
    );
    let (value, source) = lock(&core).plugin_host().settings().resolve("BOCE_API_KEY");
    assert_eq!(value.as_deref(), Some("boce-secret-9876"));
    assert_eq!(source, crate::plugins::Source::Admin);
    drop(core);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("db-wal"));
    let _ = std::fs::remove_file(path.with_extension("db-shm"));
}

#[test]
fn monitor_round_needs_the_key_and_uses_it_as_soon_as_it_is_saved() {
    let core = core_with_env(
        Vec::new(),
        Storage::in_memory().unwrap(),
        &MockClient::new(),
    );
    assert_eq!(monitor_round(&core), None);
    let run = lock(&core)
        .plugin_host()
        .settings()
        .last_run("monitor")
        .unwrap();
    assert!(run.skipped);

    lock(&core)
        .set_plugin_setting("monitor", "BOCE_API_KEY", Some("k-1234"))
        .unwrap();
    assert_eq!(monitor_round(&core), Some(MonitorSummary::default()));

    lock(&core)
        .storage_mut()
        .set_plugin_enabled("monitor", false)
        .unwrap();
    assert_eq!(monitor_round(&core), None);
}
