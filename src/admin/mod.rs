mod auth;
pub mod handlers;
mod routes;
mod templates;

pub use auth::{AdminAuth, Credentials};
pub use routes::create_admin_router;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

/// Admin error type
#[derive(Debug)]
pub enum AdminError {
    Storage(crate::storage::StorageError),
    Auth(String),
    InvalidInput(String),
}

impl From<crate::storage::StorageError> for AdminError {
    fn from(err: crate::storage::StorageError) -> Self {
        AdminError::Storage(err)
    }
}

impl IntoResponse for AdminError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AdminError::Storage(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
            AdminError::Auth(msg) => (StatusCode::UNAUTHORIZED, msg),
            AdminError::InvalidInput(msg) => (StatusCode::BAD_REQUEST, msg),
        };
        (status, message).into_response()
    }
}

pub type AdminResult<T> = Result<T, AdminError>;
