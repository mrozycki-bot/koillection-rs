use std::time::Duration;

use axum::response::{IntoResponse, Response};
use http::{header, HeaderValue, StatusCode};
use koillection_shared::{ApiErrorBody, ConstraintViolation};

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub title: String,
    pub detail: String,
    pub violations: Option<Vec<ConstraintViolation>>,
    pub retry_after: Option<Duration>,
}

impl ApiError {
    pub fn unauthorized(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: None,
            retry_after: None,
        }
    }

    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: None,
            retry_after: None,
        }
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: None,
            retry_after: None,
        }
    }

    pub fn bad_request(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: None,
            retry_after: None,
        }
    }

    pub fn unprocessable(detail: impl Into<String>, violations: Vec<ConstraintViolation>) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: Some(violations),
            retry_after: None,
        }
    }

    pub fn conflict(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: None,
            retry_after: None,
        }
    }

    pub fn too_many_requests(detail: impl Into<String>, retry_after: Duration) -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: None,
            retry_after: Some(retry_after),
        }
    }

    /// Another server that the request needs does not work.
    pub fn unavailable(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            title: "An error occurred".to_string(),
            detail: detail.into(),
            violations: None,
            retry_after: None,
        }
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        tracing::error!("Internal server error: {}", detail.into());
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            title: "An error occurred".to_string(),
            detail: "Internal Server Error".to_string(),
            violations: None,
            retry_after: None,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let is_validation = self.violations.is_some();
        let body = ApiErrorBody {
            context: Some(if is_validation {
                "/api/contexts/ConstraintViolation".to_string()
            } else {
                "/api/contexts/Error".to_string()
            }),
            id: Some(format!("/api/errors/{}", self.status.as_u16())),
            kind: Some(if is_validation {
                "ConstraintViolation".to_string()
            } else {
                "Error".to_string()
            }),
            problem_type: format!("/api/errors/{}", self.status.as_u16()),
            title: self.title,
            status: self.status.as_u16(),
            detail: self.detail.clone(),
            description: self.detail,
            violations: self.violations,
        };

        let json_bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
        let mut response = Response::new(axum::body::Body::from(json_bytes));
        *response.status_mut() = self.status;
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json; charset=utf-8"),
        );
        if let Some(delay) = self.retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(delay.as_secs()));
        }
        response
    }
}
