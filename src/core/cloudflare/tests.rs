//! Core integration tests with the mock Cloudflare client: pooling, persisted IDs, batches.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::plugins::cloudflare::testing::MockClient;
use crate::plugins::{CloudflareConfig, CloudflarePlugin, DnsAndCertStatus, PluginHost};
use crate::storage::{DomainPool, RootDomainRecord, Storage};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "tiaotiaomao-core-cf-{}-{}",
        std::process::id(),
        name
    ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn core_with(storage: Storage, mock: &MockClient, _scratch: &Path) -> Core {
    let config = CloudflareConfig {
        api_token: "test-token".into(),
        account_id: "acc".into(),
        source_ip: "203.0.113.7".parse().unwrap(),
    };
    let plugin = CloudflarePlugin::with_client(Box::new(mock.clone()), config);
    Core::with_storage(storage, PluginHost::with_cloudflare(plugin))
}

fn register(core: &mut Core, name: &str) {
    core.storage_mut()
        .add_domain(RootDomainRecord {
            root_domain: name.to_string(),
            pool: DomainPool::Entry,
            prefix: Some("go".to_string()),
            note: None,
            color: None,
            reason: None,
            pooled: false,
        })
        .unwrap();
}

fn is_pooled(core: &Core, name: &str) -> bool {
    core.storage().get_domain(name).unwrap().pooled
}

fn metadata(core: &Core, name: &str) -> CloudflareMetadata {
    core.storage()
        .get_cloudflare_metadata(name)
        .unwrap()
        .unwrap()
}

fn setup(name: &str) -> (Core, MockClient, PathBuf) {
    let dir = temp_dir(name);
    let mock = MockClient::new();
    let mut core = core_with(Storage::in_memory().unwrap(), &mock, &dir);
    register(&mut core, "example.com");
    (core, mock, dir)
}

#[test]
fn success_pools_the_domain_and_stores_ids() {
    let (mut core, mock, dir) = setup("success");
    mock.add_zone("example.com", "active");

    let out = core.add_cloudflare_domain("example.com");
    assert!(out.pooled);
    assert_eq!(out.status, DnsAndCertStatus::Success);
    assert!(out.reason.is_none());
    assert!(is_pooled(&core, "example.com"));

    let meta = metadata(&core, "example.com");
    assert_eq!(meta.zone_id, "zone-example.com");
    assert!(meta.at_record_id.is_some() && meta.wildcard_record_id.is_some());
    assert!(meta.cert_configured && meta.ns_switched);
    assert!(meta.cert_path.is_none() && meta.cert_key_path.is_none());
    assert_eq!(meta.ssl_mode.as_deref(), Some("flexible"));
    assert_eq!(meta.status, "success");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn dns_failure_keeps_the_domain_out_and_the_written_record_stored() {
    let (mut core, mock, dir) = setup("dns-fail");
    mock.add_zone("example.com", "active");
    mock.state()
        .fail_create_record_names
        .insert("*.example.com".to_string());

    let out = core.add_cloudflare_domain("example.com");
    assert!(!out.pooled);
    assert_eq!(out.status, DnsAndCertStatus::DnsFailed);
    assert_eq!(out.failed_step, Some(AddStep::WildcardRecord));
    assert!(out.reason.as_deref().unwrap().contains("* 记录"));
    assert!(!is_pooled(&core, "example.com"));

    let meta = metadata(&core, "example.com");
    assert!(meta.at_record_id.is_some());
    assert!(meta.wildcard_record_id.is_none());
    assert_eq!(meta.status, "dns_failed");
    assert_eq!(meta.failed_step.as_deref(), Some("* record"));

    // the retry finishes the job and keeps the same @ record
    mock.state().fail_create_record_names.clear();
    let retry = core.add_cloudflare_domain("example.com");
    assert!(retry.pooled);
    let meta_after = metadata(&core, "example.com");
    assert_eq!(meta_after.at_record_id, meta.at_record_id);
    assert!(meta_after.wildcard_record_id.is_some());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn ssl_failure_keeps_the_domain_out_and_is_stored_as_ssl_failed() {
    let (mut core, mock, dir) = setup("ssl-fail");
    mock.add_zone("example.com", "active");
    mock.state().ssl_readback = "strict".to_string();

    let out = core.add_cloudflare_domain("example.com");
    assert!(!out.pooled);
    assert_eq!(out.status, DnsAndCertStatus::SslFailed);
    assert_eq!(out.failed_step, Some(AddStep::SslMode));
    assert!(!is_pooled(&core, "example.com"));

    let meta = metadata(&core, "example.com");
    assert!(!meta.cert_configured);
    assert!(meta.at_record_id.is_some() && meta.wildcard_record_id.is_some());
    assert_eq!(meta.status, "ssl_failed");
    assert!(meta.ssl_mode.is_none());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn ns_not_switched_is_not_pooled_and_returns_the_name_servers() {
    let (mut core, mock, dir) = setup("ns-pending");

    // no zone yet: it is created and its name servers come back
    let out = core.add_cloudflare_domain("example.com");
    assert!(!out.pooled);
    assert!(out.zone_created);
    assert_eq!(out.status, DnsAndCertStatus::NsNotSwitched);
    assert_eq!(
        out.ns_records,
        Some(vec![
            "ada.ns.cloudflare.com".to_string(),
            "bob.ns.cloudflare.com".to_string()
        ])
    );
    assert!(!is_pooled(&core, "example.com"));
    let meta = metadata(&core, "example.com");
    assert!(!meta.ns_switched);
    assert_eq!(meta.ns_records.len(), 2);
    assert_eq!(meta.status, "ns_not_switched");

    // once Cloudflare reports the zone active, adding again pools it without a second zone
    mock.state().zones.get_mut("example.com").unwrap().status = "active".to_string();
    let retry = core.add_cloudflare_domain("example.com");
    assert!(retry.pooled && !retry.zone_created);
    assert_eq!(mock.count("create_zone"), 1);
    assert!(metadata(&core, "example.com").ns_records.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn existing_zone_is_not_created_again() {
    let (mut core, mock, dir) = setup("existing-zone");
    mock.add_zone("example.com", "active");

    let out = core.add_cloudflare_domain("example.com");
    assert!(out.pooled && !out.zone_created);
    assert_eq!(mock.count("create_zone"), 0);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn domain_missing_from_the_pool_list_is_rejected_without_requests() {
    let (mut core, mock, dir) = setup("unregistered");
    let out = core.add_cloudflare_domain("unknown.com");
    assert!(!out.pooled);
    assert_eq!(out.status, DnsAndCertStatus::ConfigError);
    assert!(mock.state().calls.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn delete_works_from_stored_ids_after_a_restart() {
    let dir = temp_dir("restart");
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join("tiaotiaomao.db");
    let certs = dir.join("certs");
    let mock = MockClient::new();
    mock.add_zone("example.com", "active");

    {
        let mut core = core_with(Storage::open(&db).unwrap(), &mock, &certs);
        register(&mut core, "example.com");
        assert!(core.add_cloudflare_domain("example.com").pooled);
    }
    assert_eq!(mock.state().records.len(), 2);

    // new process: nothing in memory, everything comes from the database
    let mut core = core_with(Storage::open(&db).unwrap(), &mock, &certs);
    let meta = metadata(&core, "example.com");
    assert!(meta.at_record_id.is_some() && meta.wildcard_record_id.is_some());

    let out = core.delete_cloudflare_domain("example.com");
    assert!(out.removed, "{:?}", out.reason);
    assert!(mock.state().records.is_empty());
    assert!(core.storage().get_domain("example.com").is_err());
    assert!(core
        .storage()
        .get_cloudflare_metadata("example.com")
        .unwrap()
        .is_none());
    drop(core);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn delete_that_cannot_finish_keeps_the_remaining_ids_for_a_retry() {
    let (mut core, mock, dir) = setup("delete-partial");
    mock.add_zone("example.com", "active");
    assert!(core.add_cloudflare_domain("example.com").pooled);
    let meta = metadata(&core, "example.com");
    let wildcard = meta.wildcard_record_id.clone().unwrap();
    mock.state().fail_delete_ids.insert(wildcard.clone());

    let out = core.delete_cloudflare_domain("example.com");
    assert!(!out.removed);
    assert!(out.reason.is_some());
    // taken out of the pool but kept, with only the failed record's ID left
    assert!(!is_pooled(&core, "example.com"));
    let kept = metadata(&core, "example.com");
    assert_eq!(kept.at_record_id, None);
    assert_eq!(kept.wildcard_record_id, Some(wildcard));
    assert_eq!(kept.status, "delete_failed");
    assert_eq!(mock.state().records.len(), 1);

    mock.state().fail_delete_ids.clear();
    let retry = core.delete_cloudflare_domain("example.com");
    assert!(retry.removed);
    assert!(mock.state().records.is_empty());
    assert!(core.storage().get_domain("example.com").is_err());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn delete_of_a_half_written_domain_removes_what_exists() {
    let (mut core, mock, dir) = setup("delete-half");
    mock.add_zone("example.com", "active");
    mock.state()
        .fail_create_record_names
        .insert("*.example.com".to_string());
    assert!(!core.add_cloudflare_domain("example.com").pooled);
    assert_eq!(mock.state().records.len(), 1);

    let out = core.delete_cloudflare_domain("example.com");
    assert!(out.removed);
    assert!(mock.state().records.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn batch_add_judges_every_domain_on_its_own() {
    let dir = temp_dir("batch-add");
    let mock = MockClient::new();
    let mut core = core_with(Storage::in_memory().unwrap(), &mock, &dir);
    for name in ["a.com", "b.com", "c.com", "d.com"] {
        register(&mut core, name);
    }
    mock.add_zone("a.com", "active");
    mock.add_zone("b.com", "active");
    mock.state().fail_get_zone.insert("b.com".to_string());
    // c.com has no zone yet: created, NS not switched. d.com is not registered in the list below
    let domains: Vec<String> = ["a.com", "b.com", "c.com", "x.com"]
        .iter()
        .map(|d| d.to_string())
        .collect();

    let results = core.add_cloudflare_domains(&domains);
    assert_eq!(results.len(), 4);
    assert!(results[0].pooled);
    assert!(!results[1].pooled);
    assert_eq!(results[1].failed_step, Some(AddStep::Zone));
    assert!(!results[2].pooled);
    assert_eq!(results[2].status, DnsAndCertStatus::NsNotSwitched);
    assert!(results[2].ns_records.is_some());
    assert!(!results[3].pooled);
    assert_eq!(results[3].status, DnsAndCertStatus::ConfigError);

    assert!(is_pooled(&core, "a.com"));
    assert!(!is_pooled(&core, "b.com"));
    assert!(!is_pooled(&core, "c.com"));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn batch_delete_judges_every_domain_on_its_own() {
    let dir = temp_dir("batch-del");
    let mock = MockClient::new();
    let mut core = core_with(Storage::in_memory().unwrap(), &mock, &dir);
    for name in ["a.com", "b.com", "c.com"] {
        register(&mut core, name);
        mock.add_zone(name, "active");
        assert!(core.add_cloudflare_domain(name).pooled);
    }
    let b_wildcard = metadata(&core, "b.com").wildcard_record_id.unwrap();
    mock.state().fail_delete_ids.insert(b_wildcard);

    let domains: Vec<String> = ["a.com", "b.com", "c.com"]
        .iter()
        .map(|d| d.to_string())
        .collect();
    let results = core.delete_cloudflare_domains(&domains);
    assert!(results[0].removed);
    assert!(!results[1].removed);
    assert!(results[2].removed);
    assert!(core.storage().get_domain("a.com").is_err());
    assert!(core.storage().get_domain("b.com").is_ok());
    assert!(core.storage().get_domain("c.com").is_err());
    fs::remove_dir_all(&dir).ok();
}
