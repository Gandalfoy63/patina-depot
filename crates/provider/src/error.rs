//! Errors returned to API clients.

use std::time::Duration;

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use patina_core::api::{ApiErrorBody, ApiErrorCode};

use crate::i18n::Locale;

/// An error that becomes an HTTP response.
///
/// Internal details are logged where they happen and never reach the body.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("no such endpoint or object")]
    NotFound,
    #[error("the client key is missing, unknown or revoked")]
    InvalidKey,
    #[error("the admin session is missing or expired")]
    NotSignedIn,
    #[error("wrong username or password")]
    WrongPassword,
    #[error("no owner account yet")]
    NoOwner,
    #[error("the CSRF token is missing or wrong")]
    Csrf,
    #[error("the request comes from outside the access mode")]
    OutsideAccessMode,
    #[error("the request does not come through the trusted proxy")]
    NotThroughProxy,
    #[error("the object belongs to someone else")]
    NotYours,
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("too many attempts")]
    RateLimited(Duration),
    #[error("download allowance used up")]
    QuotaReached,
    #[error("shared emulator data allowance used up")]
    SharingAllowanceReached,
    #[error("the data disk is almost full")]
    StorageFull,
    #[error("internal error")]
    Internal,
    /// An error whose message is in the language the client asked for. Other
    /// messages are in English, and the admin page has its own for them.
    #[error("{0}")]
    Worded(Box<ApiError>, Locale),
}

impl ApiError {
    pub fn worded_in(self, locale: Locale) -> Self {
        Self::Worded(Box::new(self), locale)
    }

    fn code(&self) -> ApiErrorCode {
        match self {
            Self::NotFound => ApiErrorCode::NotFound,
            Self::InvalidKey | Self::NotSignedIn | Self::WrongPassword | Self::NoOwner => {
                ApiErrorCode::Unauthorized
            }
            Self::Csrf | Self::OutsideAccessMode | Self::NotThroughProxy | Self::NotYours => {
                ApiErrorCode::Forbidden
            }
            Self::InvalidInput(_) => ApiErrorCode::InvalidInput,
            Self::Conflict(_) => ApiErrorCode::Conflict,
            Self::RateLimited(_) => ApiErrorCode::RateLimited,
            Self::QuotaReached => ApiErrorCode::QuotaReached,
            Self::SharingAllowanceReached => ApiErrorCode::SharingAllowanceReached,
            Self::StorageFull => ApiErrorCode::StorageFull,
            Self::Internal => ApiErrorCode::Internal,
            Self::Worded(error, _) => error.code(),
        }
    }

    fn status(&self) -> StatusCode {
        match self.code() {
            ApiErrorCode::NotFound => StatusCode::NOT_FOUND,
            ApiErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
            ApiErrorCode::Forbidden => StatusCode::FORBIDDEN,
            ApiErrorCode::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            ApiErrorCode::Conflict => StatusCode::CONFLICT,
            ApiErrorCode::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ApiErrorCode::QuotaReached | ApiErrorCode::SharingAllowanceReached => {
                StatusCode::FORBIDDEN
            }
            ApiErrorCode::StorageFull => StatusCode::INSUFFICIENT_STORAGE,
            ApiErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn message(&self) -> String {
        match self {
            Self::NotFound => {
                "This does not exist, or your key may not see it. Check the launcher and Depot versions match.".to_owned()
            }
            Self::InvalidKey => {
                "This key is unknown or was revoked. Ask the Depot owner for a new link.".to_owned()
            }
            Self::NotSignedIn => "Sign in again.".to_owned(),
            Self::WrongPassword => "Wrong username or password.".to_owned(),
            Self::NoOwner => {
                "No owner account yet. On the server, run: patina-depot owner set <username>".to_owned()
            }
            Self::Csrf => "Reload the page and try again.".to_owned(),
            Self::OutsideAccessMode => {
                "This Depot does not accept connections from your network.".to_owned()
            }
            Self::NotThroughProxy => {
                "This Depot only answers through its proxy. Open its public address instead. If you are the owner and that address does not work either, the trusted proxy in the settings may be wrong: a change made in the admin page is undone after 10 minutes.".to_owned()
            }
            Self::NotYours => "Only the person who wrote this can change it.".to_owned(),
            Self::InvalidInput(message) | Self::Conflict(message) => message.clone(),
            Self::RateLimited(wait) => match wait.as_secs().div_ceil(60) {
                0 | 1 => "Too many attempts. Try again in a minute.".to_owned(),
                minutes => format!("Too many attempts. Try again in {minutes} minutes."),
            },
            Self::QuotaReached => {
                "This device used its download allowance. Downloads go on once older ones leave the window, or ask the Depot owner.".to_owned()
            }
            Self::SharingAllowanceReached => {
                "You used your space for shared emulator data. Remove one of your shared caches, or ask the Depot owner.".to_owned()
            }
            Self::StorageFull => {
                "The Depot's disk is almost full. Ask the Depot owner to free some space.".to_owned()
            }
            Self::Internal => "The Depot failed. The owner can find details in its log.".to_owned(),
            Self::Worded(error, _) => error.message(),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(%error, "database error");
        Self::Internal
    }
}

impl From<tokio::task::JoinError> for ApiError {
    fn from(error: tokio::task::JoinError) -> Self {
        tracing::error!(%error, "background task failed");
        Self::Internal
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ApiErrorBody {
            code: self.code(),
            message: self.message(),
        };
        let mut response = (self.status(), Json(body)).into_response();
        match self {
            Self::RateLimited(wait) => {
                let seconds = wait.as_secs().max(1).to_string();
                if let Ok(value) = HeaderValue::from_str(&seconds) {
                    response.headers_mut().insert(header::RETRY_AFTER, value);
                }
            }
            Self::Worded(_, locale) => {
                response.headers_mut().insert(
                    header::CONTENT_LANGUAGE,
                    HeaderValue::from_static(locale.tag()),
                );
            }
            _ => {}
        }
        response
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
