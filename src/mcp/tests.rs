//! Tests of the MCP server: the handshake, the tools as calls to /api/v1, and the error paths.

use std::cell::RefCell;

use serde_json::{json, Value};

use super::{handle, serve, Backend, HttpBackend};
use crate::update::{parse_args, Command};

type Call = (String, String, Option<Value>);

struct Fake {
    calls: RefCell<Vec<Call>>,
    reply: Result<(u16, Value), String>,
}

impl Fake {
    fn answering(status: u16, body: Value) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            reply: Ok((status, body)),
        }
    }

    fn down() -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            reply: Err("无法连接到后台 http://127.0.0.1:1：connection refused".to_string()),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }
}

impl Backend for Fake {
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        _idempotency_key: Option<&str>,
    ) -> Result<(u16, Value), String> {
        self.calls
            .borrow_mut()
            .push((method.to_string(), path.to_string(), body.cloned()));
        self.reply.clone()
    }
}

fn ask(backend: &Fake, method: &str, params: Value) -> Value {
    handle(
        backend,
        &json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }),
    )
    .expect("a request gets an answer")
}

fn tool(backend: &Fake, name: &str, args: Value) -> Value {
    ask(
        backend,
        "tools/call",
        json!({ "name": name, "arguments": args }),
    )["result"]
        .clone()
}

fn text(result: &Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn the_handshake_lists_eight_tools() {
    let fake = Fake::answering(200, json!({}));
    let init = ask(
        &fake,
        "initialize",
        json!({ "protocolVersion": "2024-11-05" }),
    );
    assert_eq!(init["id"], 7);
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init["result"]["serverInfo"]["name"], "tiaotiaomao");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    // a notification has no id and gets no answer
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert!(handle(&fake, &note).is_none());
    assert_eq!(ask(&fake, "ping", json!({}))["result"], json!({}));
    let listed = ask(&fake, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "tiaotiaomao_context",
            "list_urls",
            "get_url",
            "create_url",
            "update_url",
            "rotate_url",
            "delete_url",
            "get_url_stats",
            "list_domains"
        ]
    );
    assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
    assert_eq!(
        ask(&fake, "resources/list", json!({}))["error"]["code"],
        -32601
    );
    let nameless = ask(&fake, "tools/call", json!({}));
    assert_eq!(nameless["error"]["code"], -32602);
    assert!(fake.calls().is_empty());
}

#[test]
fn every_tool_is_one_call_to_the_api() {
    let fake = Fake::answering(200, json!({ "id": 12, "short_code": "ab3k" }));
    let made = json!({ "name": "x", "link": "https://a.example", "entry_domain": "go.e.com" });
    let mut asked = made.clone();
    asked["request_id"] = json!("r-create");
    let r = tool(&fake, "create_url", asked);
    assert_eq!(r["isError"], false);
    assert!(text(&r).contains("\"id\": 12"));
    tool(
        &fake,
        "update_url",
        json!({ "id": 12, "note": "n", "request_id": "r-update" }),
    );
    tool(
        &fake,
        "rotate_url",
        json!({ "id": "#12", "link": "https://b.example", "request_id": "r-rotate" }),
    );
    tool(&fake, "get_url", json!({ "id": 12 }));
    tool(
        &fake,
        "delete_url",
        json!({ "id": 12, "request_id": "r-delete" }),
    );
    tool(&fake, "get_url_stats", json!({ "id": 12, "days": 3 }));
    tool(&fake, "list_domains", json!({ "pool": "entry" }));
    tool(&fake, "list_urls", json!({}));
    let calls = fake.calls();
    let seen: Vec<String> = calls.iter().map(|c| format!("{} {}", c.0, c.1)).collect();
    assert_eq!(
        seen,
        [
            "POST /api/v1/urls",
            "PATCH /api/v1/urls/12",
            "POST /api/v1/urls/12/rotate",
            "GET /api/v1/urls/12",
            "DELETE /api/v1/urls/12",
            "GET /api/v1/urls/12/stats?days=3",
            "GET /api/v1/domains?pool=entry",
            "GET /api/v1/urls"
        ]
    );
    assert_eq!(calls[0].2, Some(made));
    // the id goes into the path, not the body
    assert_eq!(calls[1].2, Some(json!({ "note": "n" })));
    assert_eq!(calls[2].2, Some(json!({ "link": "https://b.example" })));
}

#[test]
fn failures_come_back_as_is_error_with_a_chinese_reason() {
    let body =
        json!({ "error": { "code": "not_found", "message": "这条短链不存在，可能已被删除" } });
    let fake = Fake::answering(404, body);
    let r = tool(&fake, "get_url", json!({ "id": 99 }));
    assert_eq!(r["isError"], true);
    assert!(text(&r).contains("404") && text(&r).contains("这条短链不存在"));

    let silent = Fake::answering(502, Value::Null);
    let r = tool(&silent, "list_urls", json!({}));
    assert_eq!(r["isError"], true);
    assert!(text(&r).contains("502"));

    let down = Fake::down();
    let r = tool(&down, "list_urls", json!({}));
    assert_eq!(r["isError"], true);
    assert!(text(&r).contains("无法连接"));
}

#[test]
fn bad_arguments_are_refused_before_any_call() {
    let fake = Fake::answering(200, json!({}));
    for (name, args) in [
        ("get_url", json!({})),
        ("get_url", json!({ "id": 0 })),
        ("get_url", json!({ "id": "abc" })),
        ("rotate_url", json!({ "id": 1 })),
        ("list_domains", json!({ "pool": "other" })),
        ("get_url_stats", json!({ "id": 1, "days": "many" })),
        ("list_urls", json!([1, 2])),
        ("no_such_tool", json!({})),
    ] {
        let r = tool(&fake, name, args);
        assert_eq!(r["isError"], true, "{}", name);
        assert!(!text(&r).is_empty());
    }
    assert!(fake.calls().is_empty());
}

#[test]
fn serve_answers_each_line_and_stays_silent_for_notifications() {
    let fake = Fake::answering(200, json!({}));
    let lines = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string(),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
        String::new(),
        "not json".to_string(),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
    ];
    let mut out: Vec<u8> = Vec::new();
    serve(&fake, lines.join("\n").as_bytes(), &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    let replies: Vec<Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(replies[1]["error"]["code"], -32700);
    assert_eq!(replies[2]["id"], 2);
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn mcp_flags_are_read_in_both_spellings_and_never_echo_the_key() {
    let both = Command::Mcp {
        url: "http://127.0.0.1:3900".to_string(),
        token: "mh_abc".to_string(),
    };
    let spaced = args(&["mcp", "--url", "http://127.0.0.1:3900", "--token", "mh_abc"]);
    assert_eq!(parse_args(&spaced), both);
    let joined = args(&["mcp", "--url=http://127.0.0.1:3900", "--token=mh_abc"]);
    assert_eq!(parse_args(&joined), both);
    match parse_args(&args(&["mcp", "--url", "http://x", "--token"])) {
        Command::Invalid(m) => assert!(m.contains("--token")),
        other => panic!("{:?}", other),
    }
    let odd = args(&[
        "mcp",
        "--url",
        "http://x",
        "--token",
        "mh_secret",
        "--bogus",
    ]);
    match parse_args(&odd) {
        Command::Invalid(m) => assert!(!m.contains("mh_secret")),
        other => panic!("{:?}", other),
    }
    match HttpBackend::new("127.0.0.1:3000", "mh_secret") {
        Err(m) => assert!(!m.contains("mh_secret")),
        Ok(_) => panic!("an address without a scheme must be refused"),
    }
    assert!(HttpBackend::new("http://127.0.0.1:3000", "  ").is_err());
}
