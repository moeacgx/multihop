//! `POST /mcp`: the remote MCP server (Streamable HTTP, one JSON-RPC message per request).
//! Only API keys open it. The protocol is `mcp::route`, shared with the stdio command; a tool
//! call is made as a request to the `/api/v1` router of this same server, so permissions, the
//! request-id replay rule and the call log are the API's own. `tools/list` shows only the tools
//! the key may call.

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::api_v1::{authenticate, Caller, Channel, ToolName};
use super::handlers::AppState;
use crate::mcp::{self, tools, Step};

fn rpc(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

/// `GET /mcp`: there is no server-initiated stream here
pub async fn not_allowed() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST")],
        Json(json!({ "error": { "code": "method_not_allowed", "message": "/mcp 只接受 POST（JSON-RPC）" } })),
    )
        .into_response()
}

pub async fn post(State(state): State<AppState>, headers: HeaderMap, body: String) -> Response {
    let caller = match authenticate(&state, &headers).await {
        Ok(caller) => caller,
        Err(e) => return e.into_response(),
    };
    let message: Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(_) => {
            return rpc(
                StatusCode::BAD_REQUEST,
                mcp::rpc_error(&Value::Null, -32700, "不是合法的 JSON"),
            )
        }
    };
    // a notification has no id and gets no answer
    let Some(id) = message.get("id").filter(|v| !v.is_null()).cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return rpc(
            StatusCode::BAD_REQUEST,
            mcp::rpc_error(&id, -32600, "请求缺少 method"),
        );
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    match mcp::route(&id, method, &params, tools::list_for(&caller.permissions)) {
        Step::Reply(reply) => rpc(StatusCode::OK, reply),
        Step::Call { name, args } => {
            let result = run_tool(&state, &caller, &name, &args).await;
            rpc(StatusCode::OK, mcp::tool_reply(&id, result))
        }
    }
}

/// A tool call, made through the API router so its rules apply as they do for any caller
async fn run_tool(state: &AppState, caller: &Caller, name: &str, args: &Value) -> Value {
    let plan = match tools::plan(name, args) {
        Ok(plan) => plan,
        Err(text) => {
            // the call never reached the API, so the log gets it here
            log_refused(state, caller, name, args, &text).await;
            return tools::failure(&text);
        }
    };
    let method = Method::from_bytes(plan.method.as_bytes()).unwrap_or(Method::GET);
    let mut builder = Request::builder().method(method).uri(&plan.path);
    if let Some(key) = &plan.idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    let request = match &plan.body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    };
    let Ok(mut request) = request else {
        return tools::failure("无法组装这次调用");
    };
    request.extensions_mut().insert(caller.clone());
    request.extensions_mut().insert(Channel::Mcp);
    request.extensions_mut().insert(ToolName(name.to_string()));
    let response = match super::routes::api_v1_router(state.clone())
        .oneshot(request)
        .await
    {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let status = response.status().as_u16();
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap_or_default();
    tools::outcome(
        status,
        &serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn log_refused(state: &AppState, caller: &Caller, name: &str, args: &Value, reason: &str) {
    let call = crate::storage::ApiCall {
        key_id: caller.key_id,
        key_name: caller.name.clone(),
        channel: "mcp",
        operation: name.to_string(),
        url_id: args.get("id").and_then(Value::as_i64),
        ok: false,
        error: Some(reason.to_string()),
        request_id: args
            .get("request_id")
            .and_then(Value::as_str)
            .map(|s| s.chars().take(64).collect()),
        duration_ms: 0,
    };
    if let Err(e) = state
        .with_core(move |core| Ok(core.storage_mut().record_api_call(&call)?))
        .await
    {
        tracing::warn!("无法写入调用记录：{:?}", e);
    }
}
