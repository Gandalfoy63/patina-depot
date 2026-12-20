//! Errors returned to API clients.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use patina_core::api::{ApiErrorBody, ApiErrorCode};

/// An error that becomes an HTTP response.
///
/// Internal details are logged where they happen and never reach the body.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("no such endpoint")]
    NotFound,
}

impl ApiError {
    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
        }
    }

    fn body(&self) -> ApiErrorBody {
        match self {
            Self::NotFound => ApiErrorBody {
                code: ApiErrorCode::NotFound,
                message:
                    "This endpoint does not exist. Check the launcher and Depot versions match."
                        .to_owned(),
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status(), Json(self.body())).into_response()
    }
}
