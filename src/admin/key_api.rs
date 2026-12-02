//! Admin endpoints for API keys: list, make, enable or disable, delete. The plain text of a key
//! is in the answer of `create_key` and nowhere else; the list never carries it.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::handlers::{ApiJson, AppState, Authed};
use super::{validate, AdminError};
use crate::storage::ApiKeyRecord;

const KEY_GONE: &str = "这把密钥不存在，可能已被删除";

pub async fn list_keys(
    _auth: Authed,
    State(state): State<AppState>,
) -> Result<Json<Vec<ApiKeyRecord>>, AdminError> {
    let keys = state
        .with_core(|core| Ok(core.storage().list_api_keys()?))
        .await?;
    Ok(Json(keys))
}

#[derive(Debug, Deserialize)]
pub struct CreateKeyRequest {
    pub name: String,
}

pub async fn create_key(
    _auth: Authed,
    State(state): State<AppState>,
    ApiJson(req): ApiJson<CreateKeyRequest>,
) -> Result<Json<Value>, AdminError> {
    let name = validate::name(&req.name, "密钥名称").map_err(AdminError::InvalidInput)?;
    let (record, key) = state
        .with_core(move |core| Ok(core.storage_mut().create_api_key(&name)?))
        .await?;
    Ok(Json(json!({
        "id": record.id,
        "name": record.name,
        "prefix": record.prefix,
        "created_at": record.created_at,
        "key": key,
    })))
}

#[derive(Debug, Deserialize)]
pub struct DisabledRequest {
    pub disabled: bool,
}

pub async fn set_disabled(
    _auth: Authed,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    ApiJson(req): ApiJson<DisabledRequest>,
) -> Result<Json<Value>, AdminError> {
    let found = state
        .with_core(move |core| Ok(core.storage_mut().set_api_key_disabled(id, req.disabled)?))
        .await?;
    if !found {
        return Err(AdminError::InvalidInput(KEY_GONE.to_string()));
    }
    Ok(Json(json!({ "success": true })))
}

pub async fn delete_key(
    _auth: Authed,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AdminError> {
    let found = state
        .with_core(move |core| Ok(core.storage_mut().delete_api_key(id)?))
        .await?;
    if !found {
        return Err(AdminError::InvalidInput(KEY_GONE.to_string()));
    }
    Ok(Json(json!({ "success": true })))
}
