use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use std::sync::Arc;

use crate::auth::{verify_access_token, AccessClaims};
use crate::error::AppError;
use crate::state::AppState;

pub mod admin_routes;
pub mod auth_routes;
pub mod trading_routes;

pub struct AuthUser(pub AccessClaims);

#[axum::async_trait]
impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::unauthorized("missing Authorization header"))?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .ok_or_else(|| AppError::unauthorized("invalid Bearer token scheme"))?;

        let claims = verify_access_token(token, &state.config.jwt_secret)
            .map_err(|_| AppError::unauthorized("invalid or expired access token"))?;

        let is_active = state
            .sessions
            .read()
            .await
            .get(&claims.sid)
            .map(|s| !s.revoked)
            .unwrap_or(false);
        if !is_active {
            return Err(AppError::unauthorized("session revoked or expired"));
        }

        if let Some(sess) = state.sessions.write().await.get_mut(&claims.sid) {
            sess.last_seen_at = chrono::Utc::now();
        }

        Ok(Self(claims))
    }
}
