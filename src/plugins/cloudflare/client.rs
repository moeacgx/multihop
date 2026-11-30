//! Real Cloudflare API client: blocking `reqwest` over rustls (no system OpenSSL).
//! API reference: https://developers.cloudflare.com/api/

use std::net::IpAddr;
use std::sync::OnceLock;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::Method;
use serde_json::{json, Value};

use super::types::{CloudflareError, DnsRecord, HttpClient, VerifyError, ZoneInfo};

const API_BASE: &str = "https://api.cloudflare.com/client/v4";

/// Talks to the live Cloudflare v4 API. The HTTP client is built on first use, so creating
/// the plugin never touches the network stack.
pub struct RealHttpClient {
    http: OnceLock<Client>,
}

/// Decoded v4 envelope: `{ success, errors, result }`
struct Reply {
    status: u16,
    success: bool,
    errors: String,
    result: Value,
}

impl Reply {
    fn into_result(self, what: &str) -> Result<Value, String> {
        if self.success {
            Ok(self.result)
        } else {
            Err(format!("{} (HTTP {}): {}", what, self.status, self.errors))
        }
    }
}

impl RealHttpClient {
    pub fn new() -> Self {
        Self {
            http: OnceLock::new(),
        }
    }

    fn call(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
        token: &str,
    ) -> Result<Reply, CloudflareError> {
        let http = self.http.get_or_init(|| {
            Client::builder()
                .timeout(Duration::from_secs(30))
                .user_agent("multihop")
                .build()
                .expect("failed to initialise the rustls HTTP client")
        });
        let mut request = http
            .request(method, format!("{}{}", API_BASE, path))
            .bearer_auth(token)
            .query(query);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .map_err(|e| CloudflareError::ApiError(format!("request failed: {}", e)))?;
        let status = response.status().as_u16();
        let text = response
            .text()
            .map_err(|e| CloudflareError::ApiError(format!("reading response failed: {}", e)))?;
        let envelope: Value = serde_json::from_str(&text).map_err(|_| {
            CloudflareError::ApiError(format!("HTTP {}: response is not a JSON envelope", status))
        })?;
        let errors = envelope
            .get("errors")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .map(|e| {
                        let code = e.get("code").map(|c| c.to_string()).unwrap_or_default();
                        let message = e.get("message").and_then(Value::as_str).unwrap_or("");
                        format!("{}: {}", code, message)
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        Ok(Reply {
            status,
            success: envelope
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            errors,
            result: envelope.get("result").cloned().unwrap_or(Value::Null),
        })
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_string)
}

fn parse_zone(zone: &Value) -> Option<ZoneInfo> {
    Some(ZoneInfo {
        zone_id: text(zone, "id")?,
        status: text(zone, "status")?,
        ns_records: zone
            .get("name_servers")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|n| n.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

fn parse_record(record: &Value) -> Option<DnsRecord> {
    Some(DnsRecord {
        id: text(record, "id")?,
        record_type: text(record, "type")?,
        name: text(record, "name")?,
        content: text(record, "content").unwrap_or_default(),
        proxied: record
            .get("proxied")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

impl HttpClient for RealHttpClient {
    fn verify_token(&self, token: &str) -> Result<(), VerifyError> {
        let reply = match self.call(Method::GET, "/user/tokens/verify", &[], None, token) {
            Ok(reply) => reply,
            Err(CloudflareError::ApiError(m)) if m.contains("not a JSON envelope") => {
                return Err(VerifyError::Unexpected)
            }
            Err(_) => return Err(VerifyError::Network),
        };
        if !reply.success {
            return Err(VerifyError::Rejected);
        }
        match reply.result.get("status").and_then(Value::as_str) {
            Some("active") => Ok(()),
            Some(_) => Err(VerifyError::Inactive),
            None => Err(VerifyError::Unexpected),
        }
    }

    fn get_zone(&self, domain: &str, token: &str) -> Result<Option<ZoneInfo>, CloudflareError> {
        // https://developers.cloudflare.com/api/resources/zones/methods/list/
        let reply = self.call(Method::GET, "/zones", &[("name", domain)], None, token)?;
        let result = reply
            .into_result("list zones")
            .map_err(CloudflareError::ApiError)?;
        Ok(result
            .as_array()
            .and_then(|zones| zones.first())
            .and_then(parse_zone))
    }

    fn create_zone(
        &self,
        domain: &str,
        account_id: &str,
        token: &str,
    ) -> Result<ZoneInfo, CloudflareError> {
        // https://developers.cloudflare.com/api/resources/zones/methods/create/
        let body = json!({ "name": domain, "account": { "id": account_id }, "type": "full" });
        let reply = self.call(Method::POST, "/zones", &[], Some(body), token)?;
        let result = reply
            .into_result("create zone")
            .map_err(CloudflareError::ApiError)?;
        parse_zone(&result).ok_or_else(|| {
            CloudflareError::ApiError("create zone: unexpected response shape".to_string())
        })
    }

    fn find_dns_records(
        &self,
        zone_id: &str,
        name: &str,
        token: &str,
    ) -> Result<Vec<DnsRecord>, CloudflareError> {
        // https://developers.cloudflare.com/api/resources/dns/subresources/records/methods/list/
        let path = format!("/zones/{}/dns_records", zone_id);
        let query = [("name", name), ("per_page", "100")];
        let reply = self.call(Method::GET, &path, &query, None, token)?;
        let result = reply
            .into_result("list DNS records")
            .map_err(CloudflareError::DnsRecordFailed)?;
        Ok(result
            .as_array()
            .map(|list| list.iter().filter_map(parse_record).collect())
            .unwrap_or_default())
    }

    fn create_dns_record(
        &self,
        zone_id: &str,
        name: &str,
        content: &str,
        token: &str,
    ) -> Result<DnsRecord, CloudflareError> {
        // https://developers.cloudflare.com/api/resources/dns/subresources/records/methods/create/
        let record_type = match content.parse::<IpAddr>() {
            Ok(IpAddr::V4(_)) => "A",
            Ok(IpAddr::V6(_)) => "AAAA",
            Err(_) => {
                return Err(CloudflareError::DnsRecordFailed(format!(
                    "{} is not an IP address",
                    content
                )))
            }
        };
        let body = json!({
            "type": record_type,
            "name": name,
            "content": content,
            "proxied": true,
            "ttl": 1
        });
        let path = format!("/zones/{}/dns_records", zone_id);
        let reply = self.call(Method::POST, &path, &[], Some(body), token)?;
        let result = reply
            .into_result("create DNS record")
            .map_err(CloudflareError::DnsRecordFailed)?;
        parse_record(&result).ok_or_else(|| {
            CloudflareError::DnsRecordFailed(
                "create DNS record: unexpected response shape".to_string(),
            )
        })
    }

    fn delete_dns_record(
        &self,
        zone_id: &str,
        record_id: &str,
        token: &str,
    ) -> Result<(), CloudflareError> {
        // https://developers.cloudflare.com/api/resources/dns/subresources/records/methods/delete/
        let path = format!("/zones/{}/dns_records/{}", zone_id, record_id);
        let reply = self.call(Method::DELETE, &path, &[], None, token)?;
        if reply.status == 404 {
            return Ok(());
        }
        reply
            .into_result("delete DNS record")
            .map(|_| ())
            .map_err(CloudflareError::DnsRecordFailed)
    }

    fn issue_origin_certificate(
        &self,
        hostnames: &[String],
        csr_pem: &str,
        token: &str,
    ) -> Result<String, CloudflareError> {
        // https://developers.cloudflare.com/api/resources/origin_ca_certificates/methods/create/
        // 5475 days = 15 years, the longest Origin CA validity.
        let body = json!({
            "hostnames": hostnames,
            "request_type": "origin-ecc",
            "requested_validity": 5475,
            "csr": csr_pem
        });
        let reply = self.call(Method::POST, "/certificates", &[], Some(body), token)?;
        let result = reply
            .into_result("issue origin certificate")
            .map_err(CloudflareError::CertificateFailed)?;
        text(&result, "certificate")
            .filter(|cert| !cert.trim().is_empty())
            .ok_or_else(|| {
                CloudflareError::CertificateFailed(
                    "issue origin certificate: response has no certificate".to_string(),
                )
            })
    }

    fn set_ssl_mode_strict(&self, zone_id: &str, token: &str) -> Result<(), CloudflareError> {
        // https://developers.cloudflare.com/api/resources/zones/subresources/settings/methods/edit/
        // The API value for Full (strict) is "strict" ("full" is plain Full).
        let path = format!("/zones/{}/settings/ssl", zone_id);
        let reply = self.call(
            Method::PATCH,
            &path,
            &[],
            Some(json!({ "value": "strict" })),
            token,
        )?;
        let result = reply
            .into_result("set SSL mode")
            .map_err(CloudflareError::CertificateFailed)?;
        match text(&result, "value").as_deref() {
            Some("strict") => Ok(()),
            other => Err(CloudflareError::CertificateFailed(format!(
                "set SSL mode: Cloudflare reports {:?} instead of strict",
                other
            ))),
        }
    }

    fn edge_certificate_active(
        &self,
        zone_id: &str,
        hostnames: &[String],
        token: &str,
    ) -> Result<bool, CloudflareError> {
        // https://developers.cloudflare.com/api/resources/ssl/subresources/certificate_packs/methods/list/
        let path = format!("/zones/{}/ssl/certificate_packs", zone_id);
        let reply = self.call(Method::GET, &path, &[("status", "all")], None, token)?;
        let result = reply
            .into_result("list certificate packs")
            .map_err(CloudflareError::CertificateFailed)?;
        let covers_all = |pack: &Value| {
            let hosts: Vec<&str> = pack
                .get("hosts")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            hostnames.iter().all(|h| hosts.contains(&h.as_str()))
        };
        Ok(result
            .as_array()
            .map(|packs| {
                packs.iter().any(|pack| {
                    text(pack, "type").as_deref() == Some("universal")
                        && text(pack, "status").as_deref() == Some("active")
                        && covers_all(pack)
                })
            })
            .unwrap_or(false))
    }
}
