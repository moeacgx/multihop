use axum::{
    extract::State,
    response::{Html, Redirect},
    Form, Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_sessions::Session;

use crate::admin::{AdminAuth, AdminError};
use crate::storage::{
    CategoryRecord, DomainPool, ExitMode, PageOverride, RootDomainRecord, Storage, SwitchesRecord,
    UrlRecord,
};

/// Shared application state
#[derive(Clone)]
pub struct AppState {
    pub storage: Arc<Mutex<Storage>>,
    pub auth: AdminAuth,
}

const SESSION_USER_KEY: &str = "user";

/// Check if user is authenticated from session
pub async fn require_auth(session: &Session) -> Result<(), AdminError> {
    session
        .get::<String>(SESSION_USER_KEY)
        .await
        .map_err(|_| AdminError::Auth("Session error".to_string()))?
        .ok_or_else(|| AdminError::Auth("Not authenticated".to_string()))
        .map(|_| ())
}

// ============================================================================
// Login handlers
// ============================================================================

pub async fn login_page() -> Html<&'static str> {
    Html(crate::admin::templates::LOGIN_PAGE)
}

#[derive(Debug, Deserialize)]
pub struct LoginForm {
    username: String,
    password: String,
}

pub async fn login_post(
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<LoginForm>,
) -> Result<Redirect, AdminError> {
    state
        .auth
        .verify(&form.username, &form.password)
        .await
        .map_err(AdminError::Auth)?;

    session
        .insert(SESSION_USER_KEY, form.username)
        .await
        .map_err(|_| AdminError::Auth("Failed to create session".to_string()))?;

    Ok(Redirect::to("/admin/dashboard"))
}

pub async fn logout(session: Session) -> Redirect {
    let _ = session.delete().await;
    Redirect::to("/admin/login")
}

// ============================================================================
// Dashboard
// ============================================================================

pub async fn dashboard(session: Session) -> Result<Html<String>, AdminError> {
    require_auth(&session).await?;
    Ok(Html(crate::admin::templates::dashboard_page()))
}

// ============================================================================
// Domain pool handlers
// ============================================================================

#[derive(Debug, Deserialize, Serialize)]
pub struct AddDomainRequest {
    pub root_domain: String,
    pub pool: String,
    pub prefix: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AddDomainResult {
    pub success: bool,
    pub error: Option<String>,
}

pub async fn add_domain(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<AddDomainRequest>,
) -> Result<Json<AddDomainResult>, AdminError> {
    require_auth(&session).await?;
    let pool = req
        .pool
        .parse::<DomainPool>()
        .map_err(|_| AdminError::InvalidInput("Invalid pool".to_string()))?;

    let domain = RootDomainRecord {
        root_domain: req.root_domain,
        pool,
        prefix: req.prefix,
        note: req.note,
        color: None,
        reason: None,
        pooled: false,
    };

    let mut storage = state.storage.lock().await;
    match storage.add_domain(domain) {
        Ok(_) => Ok(Json(AddDomainResult {
            success: true,
            error: None,
        })),
        Err(e) => Ok(Json(AddDomainResult {
            success: false,
            error: Some(e.to_string()),
        })),
    }
}

#[derive(Debug, Deserialize)]
pub struct BatchAddDomainsRequest {
    pub domains: Vec<AddDomainRequest>,
}

#[derive(Debug, Serialize)]
pub struct BatchAddDomainsResult {
    pub results: Vec<AddDomainResult>,
}

pub async fn batch_add_domains(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<BatchAddDomainsRequest>,
) -> Result<Json<BatchAddDomainsResult>, AdminError> {
    require_auth(&session).await?;
    let domains: Result<Vec<RootDomainRecord>, AdminError> = req
        .domains
        .into_iter()
        .map(|d| {
            let pool = d.pool.parse::<DomainPool>().map_err(|_| {
                AdminError::InvalidInput(format!("Invalid pool for domain {}", d.root_domain))
            })?;

            Ok(RootDomainRecord {
                root_domain: d.root_domain,
                pool,
                prefix: d.prefix,
                note: d.note,
                color: None,
                reason: None,
                pooled: false,
            })
        })
        .collect();

    let domains = domains?;
    let mut storage = state.storage.lock().await;
    let batch_results = storage.add_domains_batch(domains);

    let results = batch_results
        .into_iter()
        .map(|r| match r {
            Ok(_) => AddDomainResult {
                success: true,
                error: None,
            },
            Err(e) => AddDomainResult {
                success: false,
                error: Some(e.to_string()),
            },
        })
        .collect();

    Ok(Json(BatchAddDomainsResult { results }))
}

#[derive(Debug, Deserialize)]
pub struct DeleteDomainsRequest {
    pub domains: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct DeleteDomainsResult {
    pub success: bool,
    pub deleted_count: usize,
    pub error: Option<String>,
}

pub async fn delete_domains(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<DeleteDomainsRequest>,
) -> Result<Json<DeleteDomainsResult>, AdminError> {
    require_auth(&session).await?;
    let mut storage = state.storage.lock().await;
    match storage.delete_domains(&req.domains) {
        Ok(count) => Ok(Json(DeleteDomainsResult {
            success: true,
            deleted_count: count,
            error: None,
        })),
        Err(e) => Ok(Json(DeleteDomainsResult {
            success: false,
            deleted_count: 0,
            error: Some(e.to_string()),
        })),
    }
}

pub async fn list_domains(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Vec<RootDomainRecord>>, AdminError> {
    require_auth(&session).await?;
    // For now, return all domains from entry pool
    let storage = state.storage.lock().await;
    let domains = storage.list_domains_by_pool(DomainPool::Entry)?;
    Ok(Json(domains))
}

// ============================================================================
// URL handlers
// ============================================================================

#[derive(Debug, Deserialize)]
pub struct CreateUrlRequest {
    pub name: String,
    pub link: String,
    pub note: Option<String>,
    pub entry_domain: String,
    pub transit_layers: Option<i32>,
    pub exit_mode: Option<String>,
    pub transit_page_override: Option<String>,
    pub exit_page_override: Option<String>,
    pub categories: Option<Vec<i64>>,
}

pub async fn create_url(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<CreateUrlRequest>,
) -> Result<Json<serde_json::Value>, AdminError> {
    require_auth(&session).await?;
    let exit_mode = req
        .exit_mode
        .as_deref()
        .unwrap_or("direct")
        .parse::<ExitMode>()
        .map_err(|_| AdminError::InvalidInput("Invalid exit mode".to_string()))?;

    let transit_page_override = req
        .transit_page_override
        .as_deref()
        .unwrap_or("follow")
        .parse::<PageOverride>()
        .map_err(|_| AdminError::InvalidInput("Invalid transit page override".to_string()))?;

    let exit_page_override = req
        .exit_page_override
        .as_deref()
        .unwrap_or("follow")
        .parse::<PageOverride>()
        .map_err(|_| AdminError::InvalidInput("Invalid exit page override".to_string()))?;

    let url = UrlRecord {
        id: None,
        name: req.name,
        link: req.link,
        note: req.note,
        entry_domain: req.entry_domain,
        transit_layers: req.transit_layers.unwrap_or(2),
        exit_mode,
        transit_page_override,
        exit_page_override,
    };

    let mut storage = state.storage.lock().await;
    let url_id = storage.create_url(url)?;

    // Add to categories if specified
    if let Some(category_ids) = req.categories {
        for cat_id in category_ids {
            storage.add_url_to_category(url_id, cat_id)?;
        }
    }

    Ok(Json(serde_json::json!({ "id": url_id })))
}

pub async fn list_urls(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Vec<UrlRecord>>, AdminError> {
    require_auth(&session).await?;
    let storage = state.storage.lock().await;
    let urls = storage.list_urls()?;
    Ok(Json(urls))
}

pub async fn delete_url(
    State(state): State<AppState>,
    session: Session,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<Json<serde_json::Value>, AdminError> {
    require_auth(&session).await?;
    let mut storage = state.storage.lock().await;
    storage.delete_url(id)?;

    Ok(Json(serde_json::json!({ "success": true })))
}

#[derive(Debug, Deserialize)]
pub struct UpdateUrlRequest {
    pub name: String,
    pub link: String,
    pub note: Option<String>,
    pub entry_domain: String,
    pub transit_layers: Option<i32>,
    pub exit_mode: Option<String>,
    pub transit_page_override: Option<String>,
    pub exit_page_override: Option<String>,
}

pub async fn update_url(
    State(state): State<AppState>,
    session: Session,
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(req): Json<UpdateUrlRequest>,
) -> Result<Json<serde_json::Value>, AdminError> {
    require_auth(&session).await?;
    let exit_mode = req
        .exit_mode
        .as_deref()
        .unwrap_or("direct")
        .parse::<ExitMode>()
        .map_err(|_| AdminError::InvalidInput("Invalid exit mode".to_string()))?;

    let transit_page_override = req
        .transit_page_override
        .as_deref()
        .unwrap_or("follow")
        .parse::<PageOverride>()
        .map_err(|_| AdminError::InvalidInput("Invalid transit page override".to_string()))?;

    let exit_page_override = req
        .exit_page_override
        .as_deref()
        .unwrap_or("follow")
        .parse::<PageOverride>()
        .map_err(|_| AdminError::InvalidInput("Invalid exit page override".to_string()))?;

    let url = UrlRecord {
        id: Some(id),
        name: req.name,
        link: req.link,
        note: req.note,
        entry_domain: req.entry_domain,
        transit_layers: req.transit_layers.unwrap_or(2),
        exit_mode,
        transit_page_override,
        exit_page_override,
    };

    let mut storage = state.storage.lock().await;
    storage.update_url(url)?;

    Ok(Json(serde_json::json!({ "success": true })))
}

#[derive(Debug, Deserialize)]
pub struct UrlCategoryRequest {
    pub category_id: i64,
}

pub async fn add_url_to_category(
    State(state): State<AppState>,
    session: Session,
    axum::extract::Path(url_id): axum::extract::Path<i64>,
    Json(req): Json<UrlCategoryRequest>,
) -> Result<Json<serde_json::Value>, AdminError> {
    require_auth(&session).await?;
    let mut storage = state.storage.lock().await;
    storage.add_url_to_category(url_id, req.category_id)?;

    Ok(Json(serde_json::json!({ "success": true })))
}

pub async fn remove_url_from_category(
    State(state): State<AppState>,
    session: Session,
    axum::extract::Path((url_id, category_id)): axum::extract::Path<(i64, i64)>,
) -> Result<Json<serde_json::Value>, AdminError> {
    require_auth(&session).await?;
    let mut storage = state.storage.lock().await;
    storage.remove_url_from_category(url_id, category_id)?;

    Ok(Json(serde_json::json!({ "success": true })))
}

pub async fn get_url_categories(
    State(state): State<AppState>,
    session: Session,
    axum::extract::Path(url_id): axum::extract::Path<i64>,
) -> Result<Json<Vec<CategoryRecord>>, AdminError> {
    require_auth(&session).await?;
    let storage = state.storage.lock().await;
    let categories = storage.get_url_categories(url_id)?;
    Ok(Json(categories))
}

// ============================================================================
// Category handlers
// ============================================================================

#[derive(Debug, Deserialize)]
pub struct CreateCategoryRequest {
    pub name: String,
    pub note: Option<String>,
}

pub async fn create_category(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<CreateCategoryRequest>,
) -> Result<Json<serde_json::Value>, AdminError> {
    require_auth(&session).await?;
    let mut storage = state.storage.lock().await;
    let cat_id = storage.create_category(req.name, req.note)?;

    Ok(Json(serde_json::json!({ "id": cat_id })))
}

pub async fn list_categories(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Vec<CategoryRecord>>, AdminError> {
    require_auth(&session).await?;
    let storage = state.storage.lock().await;
    let categories = storage.list_categories()?;
    Ok(Json(categories))
}

// ============================================================================
// Switch handlers
// ============================================================================

pub async fn get_switches(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<SwitchesRecord>, AdminError> {
    require_auth(&session).await?;
    let storage = state.storage.lock().await;
    let switches = storage.get_switches()?;
    Ok(Json(switches))
}

#[derive(Debug, Deserialize)]
pub struct UpdateSwitchesRequest {
    pub dispatch: bool,
    pub transit_page: bool,
    pub exit_page: bool,
}

pub async fn update_switches(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<UpdateSwitchesRequest>,
) -> Result<Json<serde_json::Value>, AdminError> {
    require_auth(&session).await?;
    let switches = SwitchesRecord {
        dispatch: req.dispatch,
        transit_page: req.transit_page,
        exit_page: req.exit_page,
    };

    let mut storage = state.storage.lock().await;
    storage.update_switches(switches)?;

    Ok(Json(serde_json::json!({ "success": true })))
}
