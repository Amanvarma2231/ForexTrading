use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use forex_oms::OmsError;
use forex_protocol::ApiErrorEnvelope;
use uuid::Uuid;

pub struct AppError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn unauthorized(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", msg)
    }

    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "FORBIDDEN", msg)
    }

    pub fn bad_request(code: impl Into<String>, msg: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, msg)
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "NOT_FOUND", msg)
    }
}

impl From<OmsError> for AppError {
    fn from(err: OmsError) -> Self {
        let code = err.code().to_string();
        let status = match &err {
            OmsError::NotFound(_) => StatusCode::NOT_FOUND,
            OmsError::Conflict(_) => StatusCode::CONFLICT,
            OmsError::LpUnavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            OmsError::Risk(_) | OmsError::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self::new(status, code, err.to_string())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let request_id = format!("req_{}", Uuid::new_v4().simple());
        let body = ApiErrorEnvelope::new(self.code, self.message, request_id);
        (self.status, Json(body)).into_response()
    }
}
