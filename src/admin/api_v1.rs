//! The public JSON API under `/api/v1`. Only API keys open it: an admin session cookie does
//! nothing here. Every error is `{error:{code,message}}` with one of the codes `unauthorized`,
//! `not_found`, `invalid`, `bad_json` (and `conflict` or `internal` when they apply).
//! A key never appears in a log line or in an error message.

use axum::{
    async_trait,
    extract::{FromRequest, FromRequestParts, Request},
    http::{header, request::Parts, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::de::DeserializeOwned;

use super::handlers::AppState;
use super::{storage_error_message, storage_error_status, AdminError};
use crate::storage::StorageError;

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "缺少或错误的 API 密钥，请在请求头里带上 Authorization: Bearer <密钥> 或 X-API-Key: <密钥>",
        )
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid", message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": { "code": self.code, "message": self.message } })),
        )
            .into_response()
    }
}

impl From<StorageError> for ApiError {
    fn from(err: StorageError) -> Self {
        let status = storage_error_status(&err);
        let code = match status {
            StatusCode::NOT_FOUND => "not_found",
            StatusCode::CONFLICT => "conflict",
            _ => "internal",
        };
        // database details are logged by storage_error_message, never sent out
        Self::new(status, code, storage_error_message(&err))
    }
}

impl From<AdminError> for ApiError {
    fn from(err: AdminError) -> Self {
        match err {
            AdminError::Storage(e) => e.into(),
            AdminError::InvalidInput(m) => Self::invalid(m),
            AdminError::Conflict(m) => Self::new(StatusCode::CONFLICT, "conflict", m),
            AdminError::Auth(_) => Self::unauthorized(),
            AdminError::Forbidden(m) => Self::new(StatusCode::FORBIDDEN, "forbidden", m),
            AdminError::Upstream(m) => Self::new(StatusCode::BAD_GATEWAY, "upstream", m),
            AdminError::Internal(m) => Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", m),
        }
    }
}

/// The key a request presents: `Authorization: Bearer <key>`, else `X-API-Key: <key>`
fn presented_key(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let value = value.trim();
        if value
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("bearer "))
        {
            let key = value[7..].trim();
            if !key.is_empty() {
                return Some(key.to_string());
            }
        }
    }
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// Extractor: the request carries a known, enabled API key. It runs before the body is read, so
/// a bad key is refused with 401 whatever the body is.
pub struct ApiAuth;

#[async_trait]
impl FromRequestParts<AppState> for ApiAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let key = presented_key(&parts.headers).ok_or_else(ApiError::unauthorized)?;
        let accepted = state
            .with_core(move |core| Ok(core.storage_mut().verify_api_key(&key)?))
            .await?;
        accepted.map(|_| ApiAuth).ok_or_else(ApiError::unauthorized)
    }
}

/// JSON body extractor whose rejection is the `bad_json` error
pub struct ApiBody<T>(pub T);

#[async_trait]
impl<T: DeserializeOwned> FromRequest<AppState> for ApiBody<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &AppState) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(value)) => Ok(ApiBody(value)),
            Err(_) => Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "bad_json",
                "请求体不是合法的 JSON，请设置 Content-Type: application/json 并检查字段类型",
            )),
        }
    }
}
