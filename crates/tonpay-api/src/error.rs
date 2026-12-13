use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct ApiErrorBody {
    pub error: String,
    pub code: &'static str,
}

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "BAD_REQUEST",
            message: msg.into(),
        }
    }

    pub fn unauthorized(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "UNAUTHORIZED",
            message: msg.into(),
        }
    }

    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "FORBIDDEN",
            message: msg.into(),
        }
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: "NOT_FOUND",
            message: msg.into(),
        }
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: "IDEMPOTENCY_CONFLICT",
            message: msg.into(),
        }
    }

    pub fn service_unavailable(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "SERVICE_UNAVAILABLE",
            message: msg.into(),
        }
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "INTERNAL_ERROR",
            message: msg.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ApiErrorBody {
                error: self.message,
                code: self.code,
            }),
        )
            .into_response()
    }
}

impl From<tonpay_domain::DomainError> for ApiError {
    fn from(e: tonpay_domain::DomainError) -> Self {
        Self::bad_request(e.to_string())
    }
}

impl From<tonpay_store::StoreError> for ApiError {
    fn from(e: tonpay_store::StoreError) -> Self {
        match e {
            tonpay_store::StoreError::IdempotencyConflict => Self::conflict(e.to_string()),
            tonpay_store::StoreError::NotFound(m) => Self::not_found(m),
            tonpay_store::StoreError::InvalidState(m) => Self::bad_request(m),
            other => Self::internal(other.to_string()),
        }
    }
}

impl From<tonpay_payin::PayInError> for ApiError {
    fn from(e: tonpay_payin::PayInError) -> Self {
        match e {
            tonpay_payin::PayInError::InvalidRequest(m) => Self::bad_request(m),
            tonpay_payin::PayInError::NotFound(m) => Self::not_found(m),
            tonpay_payin::PayInError::Domain(d) => d.into(),
            tonpay_payin::PayInError::Store(s) => s.into(),
            other => Self::internal(other.to_string()),
        }
    }
}

impl From<tonpay_payout::PayoutError> for ApiError {
    fn from(e: tonpay_payout::PayoutError) -> Self {
        match e {
            tonpay_payout::PayoutError::IdempotencyConflict => Self::conflict(e.to_string()),
            tonpay_payout::PayoutError::PolicyRejected(m) => Self {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                code: "POLICY_REJECTED",
                message: m,
            },
            tonpay_payout::PayoutError::BatchNotFound(m)
            | tonpay_payout::PayoutError::PayoutNotFound(m) => Self::not_found(m),
            tonpay_payout::PayoutError::InvalidState(m) => Self::bad_request(m),
            tonpay_payout::PayoutError::Domain(d) => d.into(),
            tonpay_payout::PayoutError::Store(s) => s.into(),
            other => Self::internal(other.to_string()),
        }
    }
}

impl From<tonpay_webhook::WebhookError> for ApiError {
    fn from(e: tonpay_webhook::WebhookError) -> Self {
        Self::internal(e.to_string())
    }
}
