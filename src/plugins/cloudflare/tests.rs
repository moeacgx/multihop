//! Plugin tests. They only use the mock client; no real request is made.

mod delete;

use std::fs;
use std::path::{Path, PathBuf};

use super::testing::MockClient;
use super::{AddStep, CloudflareConfig, CloudflarePlugin, DnsAndCertStatus, OperationResult};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("multihop-cf-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn setup(name: &str, ip: &str) -> (CloudflarePlugin, MockClient, PathBuf) {
    let dir = temp_dir(name);
    let mock = MockClient::new();
    let config = CloudflareConfig {
        api_token: "test-token".into(),
        account_id: "acc".into(),
        source_ip: ip.parse().unwrap(),
        cert_dir: dir.clone(),
    };
    let plugin = CloudflarePlugin::with_client(Box::new(mock.clone()), config);
    (plugin, mock, dir)
}

fn add(plugin: &CloudflarePlugin, domain: &str) -> OperationResult {
    plugin.add_domain(domain, &mut |_: &OperationResult| {})
}

#[test]
fn success_with_existing_active_zone() {
    let (plugin, mock, dir) = setup("success", "203.0.113.7");
    mock.add_zone("example.com", "active");

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::Success);
    assert!(res.cert_configured && res.ns_switched && !res.zone_created);
    assert!(res.ns_records.is_none());
    assert!(res.at_record_id.is_some() && res.wildcard_record_id.is_some());
    assert_eq!(mock.count("create_zone"), 0);
    assert_eq!(mock.count("set_ssl_mode_strict"), 1);
    assert_eq!(
        mock.count("issue_origin_certificate example.com,*.example.com"),
        1
    );

    let state = mock.state();
    assert_eq!(state.records.len(), 2);
    assert!(state
        .records
        .iter()
        .all(|(_, r)| r.proxied && r.record_type == "A"));
    let names: Vec<&str> = state.records.iter().map(|(_, r)| r.name.as_str()).collect();
    assert!(names.contains(&"example.com") && names.contains(&"*.example.com"));
    drop(state);

    assert!(Path::new(res.cert_path.as_ref().unwrap()).exists());
    assert!(Path::new(res.key_path.as_ref().unwrap()).exists());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn missing_zone_is_created_and_ns_returned() {
    let (plugin, mock, dir) = setup("missing-zone", "203.0.113.7");

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::NsNotSwitched);
    assert!(res.zone_created && !res.ns_switched && !res.cert_configured);
    assert_eq!(
        res.ns_records,
        Some(vec![
            "ada.ns.cloudflare.com".to_string(),
            "bob.ns.cloudflare.com".to_string()
        ])
    );
    assert_eq!(mock.count("create_zone"), 1);
    // records and origin certificate are already in place, only the NS switch is missing
    assert!(res.at_record_id.is_some() && res.wildcard_record_id.is_some());
    assert!(res.cert_path.is_some());
    assert_eq!(mock.count("edge_certificate_active"), 0);

    // NS switched later: the retry reuses everything and completes
    mock.state().zones.get_mut("example.com").unwrap().status = "active".to_string();
    let again = add(&plugin, "example.com");
    assert_eq!(again.status, DnsAndCertStatus::Success);
    assert!(!again.zone_created);
    assert_eq!(mock.count("create_zone"), 1);
    assert_eq!(mock.count("issue_origin_certificate"), 1);
    assert_eq!(mock.count("create_dns_record"), 2);
    assert_eq!(again.at_record_id, res.at_record_id);
    assert_eq!(mock.state().records.len(), 2);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn pending_existing_zone_is_not_success() {
    let (plugin, mock, dir) = setup("pending", "203.0.113.7");
    mock.add_zone("example.com", "pending");

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::NsNotSwitched);
    assert!(!res.zone_created);
    assert!(res.ns_records.is_some());
    assert_eq!(mock.count("create_zone"), 0);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn zone_creation_failure_is_a_dns_failure() {
    let (plugin, mock, dir) = setup("zone-fail", "203.0.113.7");
    mock.state().fail_create_zone = true;

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::DnsFailed);
    assert_eq!(res.failed_step, Some(AddStep::Zone));
    assert!(res.zone_id.is_none());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn matching_records_are_reused_not_duplicated() {
    let (plugin, mock, dir) = setup("reuse", "203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.add_record("example.com", "example.com", "A", "203.0.113.7", true);
    mock.add_record("example.com", "*.example.com", "A", "203.0.113.7", true);

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::Success);
    assert_eq!(mock.count("create_dns_record"), 0);
    assert!(res.at_record_id.as_deref().unwrap().starts_with("pre-"));
    assert!(res
        .wildcard_record_id
        .as_deref()
        .unwrap()
        .starts_with("pre-"));
    assert_eq!(mock.state().records.len(), 2);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_different_record_on_the_name_is_a_conflict() {
    let (plugin, mock, dir) = setup("conflict", "203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.add_record("example.com", "example.com", "A", "198.51.100.1", false);

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::DnsFailed);
    assert_eq!(res.failed_step, Some(AddStep::AtRecord));
    assert!(res.reason.as_deref().unwrap().contains("not overwriting"));
    assert_eq!(mock.count("create_dns_record"), 0);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn ipv6_origin_gets_aaaa_records() {
    let (plugin, mock, dir) = setup("ipv6", "2001:db8::1");
    mock.add_zone("example.com", "active");

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::Success);
    assert!(mock
        .state()
        .records
        .iter()
        .all(|(_, r)| r.record_type == "AAAA" && r.content == "2001:db8::1"));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn wildcard_failure_keeps_the_written_at_record_and_a_retry_finishes() {
    let (plugin, mock, dir) = setup("half-dns", "203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.state()
        .fail_create_record_names
        .insert("*.example.com".to_string());

    let mut seen: Vec<OperationResult> = Vec::new();
    let res = plugin.add_domain("example.com", &mut |r: &OperationResult| {
        seen.push(r.clone())
    });
    assert_eq!(res.status, DnsAndCertStatus::DnsFailed);
    assert_eq!(res.failed_step, Some(AddStep::WildcardRecord));
    assert!(res.reason.as_deref().unwrap().contains("* record"));
    assert!(res.at_record_id.is_some());
    assert!(res.wildcard_record_id.is_none());
    // the @ record was reported while the add was still running, before the failure
    assert!(seen
        .iter()
        .any(|r| r.at_record_id.is_some() && r.wildcard_record_id.is_none()));
    assert_eq!(mock.count("issue_origin_certificate"), 0);

    mock.state().fail_create_record_names.clear();
    let retry = add(&plugin, "example.com");
    assert_eq!(retry.status, DnsAndCertStatus::Success);
    assert_eq!(retry.at_record_id, res.at_record_id);
    assert_eq!(mock.state().records.len(), 2);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn origin_certificate_failure_is_a_cert_failure() {
    let (plugin, mock, dir) = setup("cert-fail", "203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.state().fail_origin_cert = true;

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::CertFailed);
    assert_eq!(res.failed_step, Some(AddStep::OriginCert));
    assert!(!res.cert_configured && res.cert_path.is_none());
    assert!(res.at_record_id.is_some() && res.wildcard_record_id.is_some());
    assert_eq!(mock.count("set_ssl_mode_strict"), 0);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn ssl_mode_failure_is_a_cert_failure() {
    let (plugin, mock, dir) = setup("ssl-fail", "203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.state().fail_ssl = true;

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::CertFailed);
    assert_eq!(res.failed_step, Some(AddStep::SslMode));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn edge_certificate_not_active_is_a_cert_failure() {
    let (plugin, mock, dir) = setup("edge-wait", "203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.state().edge_active = false;

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::CertFailed);
    assert_eq!(res.failed_step, Some(AddStep::EdgeCert));
    assert!(!res.cert_configured);
    assert!(res.cert_path.is_some());

    mock.state().edge_active = true;
    let retry = add(&plugin, "example.com");
    assert_eq!(retry.status, DnsAndCertStatus::Success);
    assert_eq!(mock.count("issue_origin_certificate"), 1);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn invalid_root_domain_is_rejected_before_any_request() {
    let (plugin, mock, dir) = setup("invalid", "203.0.113.7");
    for bad in ["../evil.com", "Example.com", "nodot", "a b.com", ""] {
        let res = add(&plugin, bad);
        assert_eq!(res.status, DnsAndCertStatus::ConfigError, "{:?}", bad);
    }
    assert!(mock.state().calls.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn one_failing_domain_in_a_batch_does_not_affect_the_others() {
    let (plugin, mock, dir) = setup("batch", "203.0.113.7");
    mock.add_zone("a.com", "active");
    mock.add_zone("b.com", "active");
    mock.add_zone("c.com", "active");
    mock.state().fail_get_zone.insert("b.com".to_string());

    let domains = vec![
        "a.com".to_string(),
        "b.com".to_string(),
        "c.com".to_string(),
    ];
    let results = plugin.add_domains(&domains, &mut |_: &OperationResult| {});
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].root_domain, "a.com");
    assert_eq!(results[0].status, DnsAndCertStatus::Success);
    assert_eq!(results[1].root_domain, "b.com");
    assert_eq!(results[1].status, DnsAndCertStatus::DnsFailed);
    assert_eq!(results[1].failed_step, Some(AddStep::Zone));
    assert_eq!(results[2].root_domain, "c.com");
    assert_eq!(results[2].status, DnsAndCertStatus::Success);
    // each domain has its own certificate files
    assert_ne!(results[0].cert_path, results[2].cert_path);
    assert_eq!(mock.state().records.len(), 4);
    fs::remove_dir_all(&dir).ok();
}
