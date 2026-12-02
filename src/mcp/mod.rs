//! `tiaotiaomao mcp` (old name `multihop mcp`): a stdio MCP server. One JSON-RPC message per
//! line on standard input, one answer per line on standard output. Standard output carries the
//! protocol and nothing else; logs go to standard error. Every tool is an HTTP call to
//! `/api/v1`, so the rules and the permissions are the ones the API enforces. The key is sent in
//! a header and is never written to any output.
//!
//! The protocol (`route`) and the tools (`tools`) are shared with the remote `POST /mcp` of the
//! admin server (`admin/mcp_http.rs`), which answers the same messages over HTTP.

pub mod tools;

use std::io::{BufRead, Write};
use std::time::Duration;

use serde_json::{json, Value};

pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// Where tool calls go. The real one is HTTP; tests use a fake.
pub trait Backend {
    /// Status code and JSON body (null when the body is not JSON), or a Chinese reason.
    /// `idempotency_key` is sent as the `Idempotency-Key` header of a write.
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        idempotency_key: Option<&str>,
    ) -> Result<(u16, Value), String>;
}

pub struct HttpBackend {
    base: String,
    token: String,
    client: reqwest::blocking::Client,
}

impl HttpBackend {
    pub fn new(url: &str, token: &str) -> Result<Self, String> {
        let base = url.trim().trim_end_matches('/').to_string();
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err(
                "后台地址必须以 http:// 或 https:// 开头，例如 http://127.0.0.1:3000".to_string(),
            );
        }
        if token.trim().is_empty() {
            return Err(
                "缺少 API 密钥，请用 --token 或环境变量 TIAOTIAOMAO_API_TOKEN 提供".to_string(),
            );
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("无法创建 HTTP 客户端：{}", e.without_url()))?;
        Ok(Self {
            base,
            token: token.trim().to_string(),
            client,
        })
    }
}

impl Backend for HttpBackend {
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        idempotency_key: Option<&str>,
    ) -> Result<(u16, Value), String> {
        let method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|_| "请求方法不正确".to_string())?;
        let mut request = self
            .client
            .request(method, format!("{}{}", self.base, path))
            .header("Authorization", format!("Bearer {}", self.token));
        if let Some(key) = idempotency_key {
            request = request.header("Idempotency-Key", key);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request
            .send()
            .map_err(|e| format!("无法连接到后台 {}：{}", self.base, e.without_url()))?;
        let status = response.status().as_u16();
        let text = response
            .text()
            .map_err(|e| format!("读取后台回应失败：{}", e.without_url()))?;
        Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }
}

fn ok(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn err(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// What a message asks for
pub enum Step {
    /// Answered by the protocol itself
    Reply(Value),
    /// A tool call, for the caller to run
    Call { name: String, args: Value },
}

/// Route one request (a message with an id). `tools` is what `tools/list` shows: the stdio
/// command shows every tool, the remote endpoint only those the key may call.
pub fn route(id: &Value, method: &str, params: &Value, tools: Vec<Value>) -> Step {
    Step::Reply(match method {
        "initialize" => ok(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "tiaotiaomao", "version": crate::update::CURRENT_VERSION },
            }),
        ),
        "ping" => ok(id, json!({})),
        "tools/list" => ok(id, json!({ "tools": tools })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Step::Reply(err(id, -32602, "tools/call 缺少工具名 name"));
            };
            return Step::Call {
                name: name.to_string(),
                args: params.get("arguments").cloned().unwrap_or(Value::Null),
            };
        }
        other => err(id, -32601, &format!("不支持的方法 {}", other)),
    })
}

/// The JSON-RPC answer of a tool result
pub fn tool_reply(id: &Value, result: Value) -> Value {
    ok(id, result)
}

/// A JSON-RPC error answer
pub fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    err(id, code, message)
}

/// The answer to one message, or nothing for a notification (a message without an id)
pub fn handle(backend: &dyn Backend, message: &Value) -> Option<Value> {
    let id = message.get("id").filter(|v| !v.is_null())?;
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return Some(err(id, -32600, "请求缺少 method"));
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    Some(match route(id, method, &params, tools::list()) {
        Step::Reply(reply) => reply,
        Step::Call { name, args } => ok(id, tools::call(backend, &name, &args)),
    })
}

/// Read lines until the input ends, answering each message on its own line
pub fn serve(
    backend: &dyn Backend,
    input: impl BufRead,
    mut output: impl Write,
) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(message) => handle(backend, &message),
            Err(_) => Some(err(&Value::Null, -32700, "不是合法的 JSON")),
        };
        if let Some(reply) = reply {
            writeln!(output, "{}", reply)?;
            output.flush()?;
        }
    }
    Ok(())
}

/// Run the command and return the exit code
pub fn run(url: &str, token: &str) -> i32 {
    let backend = match HttpBackend::new(url, token) {
        Ok(backend) => backend,
        Err(message) => {
            eprintln!("{}", message);
            return 2;
        }
    };
    eprintln!("tiaotiaomao mcp 已启动，后台地址：{}", url.trim());
    let stdin = std::io::stdin();
    match serve(&backend, stdin.lock(), std::io::stdout().lock()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("MCP 读写失败：{}", e);
            1
        }
    }
}

#[cfg(test)]
mod tests;
