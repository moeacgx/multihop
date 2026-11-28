use axum::{
    routing::{delete, get, post, put},
    Router,
};
use time::Duration as SignedDuration;
use tower_http::trace::TraceLayer;
use tower_sessions::{Expiry, MemoryStore, SessionManagerLayer};

use super::handlers::{self, AppState};

pub fn create_admin_router(state: AppState) -> Router {
    // Create session store
    let session_store = MemoryStore::default();

    // Read secure cookie setting from environment (default true)
    let secure_cookie = std::env::var("ADMIN_COOKIE_SECURE")
        .ok()
        .and_then(|v| v.parse::<bool>().ok())
        .unwrap_or(true);

    let session_layer = SessionManagerLayer::new(session_store)
        .with_secure(secure_cookie)
        .with_same_site(tower_sessions::cookie::SameSite::Lax)
        .with_expiry(Expiry::OnInactivity(SignedDuration::seconds(3600))); // 1 hour

    Router::new()
        // Public routes
        .route("/admin/login", get(handlers::login_page))
        .route("/admin/login", post(handlers::login_post))
        // Protected routes
        .route("/admin/logout", post(handlers::logout))
        .route("/admin/dashboard", get(handlers::dashboard))
        // Domain management
        .route("/admin/api/domains", post(handlers::add_domain))
        .route(
            "/admin/api/domains/batch",
            post(handlers::batch_add_domains),
        )
        .route("/admin/api/domains", delete(handlers::delete_domains))
        .route("/admin/api/domains", get(handlers::list_domains))
        // URL management
        .route("/admin/api/urls", post(handlers::create_url))
        .route("/admin/api/urls", get(handlers::list_urls))
        .route("/admin/api/urls/:id", put(handlers::update_url))
        .route("/admin/api/urls/:id", delete(handlers::delete_url))
        .route(
            "/admin/api/urls/:id/categories",
            get(handlers::get_url_categories),
        )
        .route(
            "/admin/api/urls/:id/categories",
            post(handlers::add_url_to_category),
        )
        .route(
            "/admin/api/urls/:id/categories/:category_id",
            delete(handlers::remove_url_from_category),
        )
        // Category management
        .route("/admin/api/categories", post(handlers::create_category))
        .route("/admin/api/categories", get(handlers::list_categories))
        // Global switches
        .route("/admin/api/switches", get(handlers::get_switches))
        .route("/admin/api/switches", put(handlers::update_switches))
        .with_state(state)
        .layer(session_layer)
        .layer(TraceLayer::new_for_http())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::{AdminAuth, Credentials};
    use crate::storage::Storage;
    use axum::body::Body;
    use axum::http::{header, Request, StatusCode};
    use http_body_util::BodyExt;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    async fn create_test_app() -> Router {
        let storage = Storage::in_memory().unwrap();
        let creds = Credentials::from_password("admin".to_string(), "password").unwrap();
        let auth = AdminAuth::new(Some(creds));

        let state = AppState {
            storage: Arc::new(Mutex::new(storage)),
            auth,
        };

        create_admin_router(state)
    }

    async fn login(app: &Router) -> String {
        let login_body = "username=admin&password=password";
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/admin/login")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(login_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        // Extract session cookie
        response
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.split(';').next().unwrap_or("").to_string())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn test_login_page_accessible() {
        let app = create_test_app().await;

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/admin/login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_dashboard_requires_auth() {
        let app = create_test_app().await;

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/admin/dashboard")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_login_success() {
        let app = create_test_app().await;
        let cookie = login(&app).await;

        assert!(!cookie.is_empty(), "Should receive session cookie");

        // Verify we can access dashboard with the cookie
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/admin/dashboard")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_login_wrong_password() {
        let app = create_test_app().await;

        let login_body = "username=admin&password=wrongpassword";
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/admin/login")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(login_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_batch_add_delete_domains_authenticated() {
        let app = create_test_app().await;
        let cookie = login(&app).await;

        // Batch add domains
        let add_body = r#"{"domains": [
            {"root_domain": "test1.com", "pool": "entry", "prefix": "s1", "note": "Test 1"},
            {"root_domain": "test2.com", "pool": "entry", "prefix": "s2", "note": "Test 2"}
        ]}"#;

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/admin/api/domains/batch")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(add_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        // Delete domains
        let delete_body = r#"{"domains": ["test1.com", "test2.com"]}"#;
        let response = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/admin/api/domains")
                    .header(header::COOKIE, cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(delete_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_create_update_url_authenticated() {
        let app = create_test_app().await;
        let cookie = login(&app).await;

        // Create URL
        let create_body = r#"{"name": "Test URL", "link": "https://example.com", "note": "Test note", "entry_domain": "test.com", "transit_layers": 2, "exit_mode": "direct", "transit_page_override": "follow", "exit_page_override": "follow"}"#;

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/admin/api/urls")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(create_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body_bytes = response.into_body().collect().await.unwrap().to_bytes();
        let result: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        let url_id = result["id"].as_i64().unwrap();

        // Update URL
        let update_body = r#"{"name": "Updated URL", "link": "https://updated.com", "note": "Updated note", "entry_domain": "updated.com", "transit_layers": 3, "exit_mode": "nested", "transit_page_override": "on", "exit_page_override": "off"}"#;

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/admin/api/urls/{}", url_id))
                    .header(header::COOKIE, cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(update_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_url_category_operations_authenticated() {
        let app = create_test_app().await;
        let cookie = login(&app).await;

        // Create category
        let cat_body = r#"{"name": "Test Category", "note": "Test note"}"#;
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/admin/api/categories")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(cat_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = response.into_body().collect().await.unwrap().to_bytes();
        let result: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        let cat_id = result["id"].as_i64().unwrap();

        // Create URL
        let url_body =
            r#"{"name": "Test URL", "link": "https://example.com", "entry_domain": "test.com"}"#;
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/admin/api/urls")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(url_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        let body_bytes = response.into_body().collect().await.unwrap().to_bytes();
        let result: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        let url_id = result["id"].as_i64().unwrap();

        // Add URL to category
        let add_cat_body = format!(r#"{{"category_id": {}}}"#, cat_id);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/admin/api/urls/{}/categories", url_id))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(add_cat_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        // Get URL categories
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/admin/api/urls/{}/categories", url_id))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        // Remove URL from category
        let response = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/admin/api/urls/{}/categories/{}", url_id, cat_id))
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_switches_operations_authenticated() {
        let app = create_test_app().await;
        let cookie = login(&app).await;

        // Update switches
        let update_body = r#"{"dispatch": true, "transit_page": false, "exit_page": true}"#;
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/admin/api/switches")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(update_body))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        // Get switches
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/admin/api/switches")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }
}
