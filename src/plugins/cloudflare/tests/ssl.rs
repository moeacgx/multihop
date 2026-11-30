//! SSL mode tests: flexible is set and read back, and nothing about origin certificates is sent.

use super::*;

#[test]
fn success_sets_flexible_and_sends_no_origin_ca_request() {
    let (plugin, mock) = setup("203.0.113.7");
    mock.add_zone("example.com", "active");

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::Success);
    assert_eq!(res.ssl_mode.as_deref(), Some("flexible"));

    let state = mock.state();
    assert_eq!(
        state.ssl_modes.get("zone-example.com").map(String::as_str),
        Some("flexible")
    );
    assert_eq!(
        state
            .calls
            .iter()
            .filter(|c| c.starts_with("set_ssl_mode_flexible"))
            .count(),
        1
    );
    assert!(state
        .calls
        .iter()
        .all(|c| !c.to_lowercase().contains("origin") && !c.contains("strict")));
}

#[test]
fn a_readback_that_is_not_flexible_fails_the_ssl_step_in_chinese() {
    let (plugin, mock) = setup("203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.state().ssl_readback = "strict".to_string();

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::SslFailed);
    assert_eq!(res.failed_step, Some(AddStep::SslMode));
    let reason = res.reason.as_deref().unwrap();
    assert!(
        reason.contains("SSL 模式") && reason.contains("不是灵活"),
        "{}",
        reason
    );
    assert!(res.ssl_mode.is_none());
    assert!(!res.cert_configured);
    // the records written before are still reported, and the edge certificate is not checked
    assert!(res.at_record_id.is_some() && res.wildcard_record_id.is_some());
    assert_eq!(mock.count("edge_certificate_active"), 0);
}

#[test]
fn a_refused_change_is_a_chinese_ssl_failure_and_a_retry_recovers() {
    let (plugin, mock) = setup("203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.state().fail_ssl = true;

    let res = add(&plugin, "example.com");
    assert_eq!(res.status, DnsAndCertStatus::SslFailed);
    assert_eq!(res.failed_step, Some(AddStep::SslMode));
    assert!(res
        .reason
        .as_deref()
        .unwrap()
        .contains("设置 SSL 模式没有成功"));

    mock.state().fail_ssl = false;
    let retry = add(&plugin, "example.com");
    assert_eq!(retry.status, DnsAndCertStatus::Success);
    assert_eq!(retry.at_record_id, res.at_record_id);
    assert_eq!(mock.count("create_dns_record"), 2);
}

#[test]
fn set_ssl_flexible_alone_touches_only_the_ssl_mode() {
    let (plugin, mock) = setup("203.0.113.7");
    plugin.set_ssl_flexible("zone-example.com").unwrap();
    assert_eq!(
        mock.state().calls,
        vec!["set_ssl_mode_flexible zone-example.com".to_string()]
    );

    mock.state().ssl_readback = "full".to_string();
    let err = plugin
        .set_ssl_flexible("zone-example.com")
        .unwrap_err()
        .to_string();
    assert!(err.contains("不是灵活"), "{}", err);
}
