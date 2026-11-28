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
    let session_layer = SessionManagerLayer::new(session_store)
        .with_secure(false) // Set to true in production with HTTPS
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
        .route("/admin/api/urls/:id", delete(handlers::delete_url))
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
    use axum::http::{Request, StatusCode};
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
}
