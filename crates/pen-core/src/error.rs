//! Unified API error envelope.
//!
//! Shape parity with the former Express stack: JSON `{ error, code, ... }`.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{message}")]
    BadRequest {
        code: &'static str,
        message: String,
        #[source]
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
    },

    #[error("{message}")]
    Unauthorized {
        code: &'static str,
        message: String,
    },

    #[error("{message}")]
    Forbidden {
        code: &'static str,
        message: String,
        details: Option<Value>,
    },

    #[error("{message}")]
    NotFound {
        code: &'static str,
        message: String,
    },

    #[error("{message}")]
    Conflict {
        code: &'static str,
        message: String,
    },

    #[error("too many requests")]
    TooManyRequests {
        code: &'static str,
        message: String,
        retry_after_seconds: Option<u64>,
    },

    #[error("service unavailable: {message}")]
    ServiceUnavailable {
        code: &'static str,
        message: String,
    },

    #[error("{message}")]
    PaidPlanRequired {
        code: &'static str,
        message: String,
    },

    #[error("internal error: {0}")]
    Internal(#[source] anyhow::Error),
}

impl ApiError {
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::BadRequest {
            code,
            message: message.into(),
            source: None,
        }
    }

    pub fn unauthorized(code: &'static str, message: impl Into<String>) -> Self {
        Self::Unauthorized {
            code,
            message: message.into(),
        }
    }

    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::Forbidden {
            code,
            message: message.into(),
            details: None,
        }
    }

    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self::NotFound {
            code,
            message: message.into(),
        }
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::Conflict {
            code,
            message: message.into(),
        }
    }

    pub fn rate_limited(
        code: &'static str,
        message: impl Into<String>,
        retry_after_seconds: Option<u64>,
    ) -> Self {
        Self::TooManyRequests {
            code,
            message: message.into(),
            retry_after_seconds,
        }
    }

    pub fn internal(err: impl Into<anyhow::Error>) -> Self {
        Self::Internal(err.into())
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest { .. } => StatusCode::BAD_REQUEST,
            Self::Unauthorized { .. } => StatusCode::UNAUTHORIZED,
            Self::Forbidden { .. } => StatusCode::FORBIDDEN,
            Self::NotFound { .. } => StatusCode::NOT_FOUND,
            Self::Conflict { .. } => StatusCode::CONFLICT,
            Self::TooManyRequests { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::ServiceUnavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
            Self::PaidPlanRequired { .. } => StatusCode::FORBIDDEN,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest { code, .. }
            | Self::Unauthorized { code, .. }
            | Self::Forbidden { code, .. }
            | Self::NotFound { code, .. }
            | Self::Conflict { code, .. }
            | Self::TooManyRequests { code, .. }
            | Self::ServiceUnavailable { code, .. }
            | Self::PaidPlanRequired { code, .. } => code,
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    pub fn to_json(&self) -> Value {
        let mut body = json!({
            "error": self.to_string(),
            "code": self.code(),
            "success": false,
        });
        match self {
            Self::Forbidden { details: Some(d), .. } => {
                body["details"] = d.clone();
            }
            Self::TooManyRequests {
                retry_after_seconds: Some(s),
                ..
            } => {
                body["retryAfter"] = json!(s);
            }
            Self::PaidPlanRequired { .. } => {
                body["upgradeRequired"] = json!(true);
            }
            _ => {}
        }
        body
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        if matches!(self, Self::Internal(_)) {
            tracing::error!(error = %self, "internal server error");
        }
        let mut resp = (status, axum::Json(self.to_json())).into_response();
        if let Self::TooManyRequests {
            retry_after_seconds: Some(s),
            ..
        } = &self
        {
            if let Ok(val) = axum::http::HeaderValue::from_str(&s.to_string()) {
                resp.headers_mut().insert("retry-after", val);
            }
        }
        resp
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::RowNotFound => Self::NotFound {
                code: "NOT_FOUND",
                message: "Resource not found".into(),
            },
            sqlx::Error::Database(db_err) if db_err.is_unique_violation() => Self::Conflict {
                code: "ALREADY_EXISTS",
                message: "Resource already exists".into(),
            },
            _ => Self::Internal(e.into()),
        }
    }
}

impl From<redis::RedisError> for ApiError {
    fn from(e: redis::RedisError) -> Self {
        Self::Internal(anyhow::anyhow!("redis error: {e}"))
    }
}

impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        Self::Internal(anyhow::anyhow!("http client error: {e}"))
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        Self::bad_request("INVALID_JSON", e.to_string())
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        ApiError::internal(err)
    }
}
