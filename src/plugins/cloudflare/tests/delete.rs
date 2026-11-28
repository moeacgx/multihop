//! Delete tests: records are removed by the IDs the core kept in storage.

use super::*;

#[test]
fn deletes_both_records_by_stored_ids() {
    let (plugin, mock, dir) = setup("del-both", "203.0.113.7");
    mock.add_zone("example.com", "active");
    let res = add(&plugin, "example.com");
    assert_eq!(mock.state().records.len(), 2);

    let outcome = plugin.delete_domain(
        res.zone_id.as_deref().unwrap(),
        res.at_record_id.as_deref(),
        res.wildcard_record_id.as_deref(),
    );
    assert!(outcome.is_complete());
    assert!(outcome.errors.is_empty());
    assert!(mock.state().records.is_empty());
    // only the records are removed; the origin certificate files stay
    assert!(Path::new(res.cert_path.as_ref().unwrap()).exists());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_record_that_cannot_be_deleted_is_reported_for_retry() {
    let (plugin, mock, dir) = setup("del-partial", "203.0.113.7");
    mock.add_zone("example.com", "active");
    let res = add(&plugin, "example.com");
    let wildcard = res.wildcard_record_id.clone().unwrap();
    mock.state().fail_delete_ids.insert(wildcard.clone());

    let outcome = plugin.delete_domain(
        res.zone_id.as_deref().unwrap(),
        res.at_record_id.as_deref(),
        Some(wildcard.as_str()),
    );
    assert!(!outcome.is_complete());
    assert_eq!(outcome.at_remaining, None);
    assert_eq!(outcome.wildcard_remaining, Some(wildcard.clone()));
    assert_eq!(outcome.errors.len(), 1);
    assert_eq!(mock.state().records.len(), 1);

    // retry once Cloudflare accepts the delete again
    mock.state().fail_delete_ids.clear();
    let retry = plugin.delete_domain(
        res.zone_id.as_deref().unwrap(),
        None,
        Some(wildcard.as_str()),
    );
    assert!(retry.is_complete());
    assert!(mock.state().records.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn half_written_domain_deletes_the_record_it_has() {
    let (plugin, mock, dir) = setup("del-half", "203.0.113.7");
    mock.add_zone("example.com", "active");
    mock.state()
        .fail_create_record_names
        .insert("*.example.com".to_string());
    let res = add(&plugin, "example.com");
    assert!(res.wildcard_record_id.is_none());

    let outcome = plugin.delete_domain(
        res.zone_id.as_deref().unwrap(),
        res.at_record_id.as_deref(),
        res.wildcard_record_id.as_deref(),
    );
    assert!(outcome.is_complete());
    assert!(mock.state().records.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_already_deleted_record_counts_as_deleted() {
    let (plugin, mock, dir) = setup("del-gone", "203.0.113.7");
    let outcome = plugin.delete_domain("zone-example.com", Some("rec-404"), Some("rec-405"));
    assert!(outcome.is_complete());
    assert_eq!(mock.count("delete_dns_record"), 2);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn no_stored_ids_means_nothing_to_delete() {
    let (plugin, mock, dir) = setup("del-none", "203.0.113.7");
    let outcome = plugin.delete_domain("zone-example.com", None, None);
    assert!(outcome.is_complete());
    assert!(mock.state().calls.is_empty());
    fs::remove_dir_all(&dir).ok();
}
