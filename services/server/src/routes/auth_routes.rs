use axum::extract::{Path, State};
use axum::Json;
use chrono::{Duration, Utc};
use forex_protocol::{
    AuthTokensResponse, ConfirmTwoFaRequest, EnrollTwoFaResponse, GenericOkResponse, LoginRequest,
    LoginResponse, LogoutRequest, RefreshTokenRequest, RegisterPushTokenRequest, SessionDto,
    TwoFactorRequest, UserProfileDto,
};
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{
    hash_token, sign_access_token, verify_password, verify_totp, SessionRecord, TwoFaChallenge,
    UserRecord,
};
use crate::error::AppError;
use crate::routes::AuthUser;
use crate::state::AppState;

async fn issue_tokens_for_user(
    state: &AppState,
    user: &UserRecord,
    device_name: String,
    platform: String,
) -> Result<(String, String, u64, String), AppError> {
    let session_id = format!("sess_{}", Uuid::new_v4().simple());
    let refresh_raw = format!("rt_{}_{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let now = Utc::now();

    let sess = SessionRecord {
        session_id: session_id.clone(),
        user_id: user.user_id.clone(),
        device_name,
        platform,
        refresh_token_hash: hash_token(&refresh_raw),
        push_token: None,
        revoked: false,
        created_at: now,
        last_seen_at: now,
    };
    state
        .sessions
        .write()
        .await
        .insert(session_id.clone(), sess);

    let access_token = sign_access_token(
        user,
        &session_id,
        &state.config.jwt_secret,
        state.config.access_token_ttl_secs,
    )
    .map_err(|e| AppError::bad_request("TOKEN_SIGN_ERROR", e))?;

    Ok((
        access_token,
        refresh_raw,
        state.config.access_token_ttl_secs,
        session_id,
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    request_body = LoginRequest,
    responses((status = 200, body = LoginResponse))
)]
pub async fn login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, AppError> {
    let user = state
        .users
        .read()
        .await
        .values()
        .find(|u| u.email.eq_ignore_ascii_case(req.email.trim()))
        .cloned()
        .ok_or_else(|| AppError::unauthorized("invalid email or password"))?;

    if user.status != "active" {
        return Err(AppError::forbidden("account is suspended"));
    }

    if !verify_password(&req.password, &user.password_hash) {
        return Err(AppError::unauthorized("invalid email or password"));
    }

    if user.two_fa_enabled {
        let challenge_token = format!("2fa_{}", Uuid::new_v4().simple());
        state.two_fa_challenges.write().await.insert(
            challenge_token.clone(),
            TwoFaChallenge {
                user_id: user.user_id.clone(),
                device_name: req.device_name,
                platform: req.platform,
                expires_at: Utc::now() + Duration::minutes(5),
            },
        );
        return Ok(Json(LoginResponse {
            requires_2fa: true,
            challenge_token: Some(challenge_token),
            access_token: None,
            refresh_token: None,
            expires_in: None,
            session_id: None,
        }));
    }

    let (access, refresh, expires_in, session_id) =
        issue_tokens_for_user(&state, &user, req.device_name, req.platform).await?;

    state
        .oms
        .append_audit(
            &user.user_id,
            &user.role,
            "AUTH_LOGIN",
            "session",
            &session_id,
            "{}".into(),
        )
        .await;

    Ok(Json(LoginResponse {
        requires_2fa: false,
        challenge_token: None,
        access_token: Some(access),
        refresh_token: Some(refresh),
        expires_in: Some(expires_in),
        session_id: Some(session_id),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/2fa",
    request_body = TwoFactorRequest,
    responses((status = 200, body = AuthTokensResponse))
)]
pub async fn verify_2fa(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TwoFactorRequest>,
) -> Result<Json<AuthTokensResponse>, AppError> {
    let challenge = state
        .two_fa_challenges
        .write()
        .await
        .remove(&req.challenge_token)
        .ok_or_else(|| AppError::unauthorized("invalid or expired 2FA challenge"))?;

    if challenge.expires_at < Utc::now() {
        return Err(AppError::unauthorized("2FA challenge expired"));
    }

    let user = state
        .users
        .read()
        .await
        .get(&challenge.user_id)
        .cloned()
        .ok_or_else(|| AppError::unauthorized("user not found"))?;

    let valid_totp = user
        .totp_secret_base32
        .as_deref()
        .map(|sec| verify_totp(sec, &req.code))
        .unwrap_or(false);

    if !valid_totp {
        return Err(AppError::unauthorized("invalid 2FA code"));
    }

    let (access_token, refresh_token, expires_in, session_id) =
        issue_tokens_for_user(&state, &user, challenge.device_name, challenge.platform).await?;

    Ok(Json(AuthTokensResponse {
        access_token,
        refresh_token,
        expires_in,
        session_id,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/refresh",
    request_body = RefreshTokenRequest,
    responses((status = 200, body = AuthTokensResponse))
)]
pub async fn refresh_token(
    State(state): State<Arc<AppState>>,
    Json(req): Json<RefreshTokenRequest>,
) -> Result<Json<AuthTokensResponse>, AppError> {
    let incoming_hash = hash_token(&req.refresh_token);
    let mut sessions = state.sessions.write().await;
    let sess = sessions
        .values_mut()
        .find(|s| !s.revoked && s.refresh_token_hash == incoming_hash)
        .ok_or_else(|| AppError::unauthorized("invalid or revoked refresh token"))?;

    let ttl = i64::try_from(state.config.refresh_token_ttl_secs).unwrap_or(604_800);
    if sess.last_seen_at + Duration::seconds(ttl) < Utc::now() {
        sess.revoked = true;
        return Err(AppError::unauthorized("refresh token expired"));
    }

    let new_refresh = format!("rt_{}_{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sess.refresh_token_hash = hash_token(&new_refresh);
    sess.last_seen_at = Utc::now();
    let user_id = sess.user_id.clone();
    let session_id = sess.session_id.clone();
    drop(sessions);

    let user = state
        .users
        .read()
        .await
        .get(&user_id)
        .cloned()
        .ok_or_else(|| AppError::unauthorized("user not found"))?;

    let access_token = sign_access_token(
        &user,
        &session_id,
        &state.config.jwt_secret,
        state.config.access_token_ttl_secs,
    )
    .map_err(|e| AppError::bad_request("TOKEN_SIGN_ERROR", e))?;

    Ok(Json(AuthTokensResponse {
        access_token,
        refresh_token: new_refresh,
        expires_in: state.config.access_token_ttl_secs,
        session_id,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    request_body = LogoutRequest,
    responses((status = 200, body = GenericOkResponse))
)]
pub async fn logout(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Json(_req): Json<LogoutRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    if let Some(sess) = state.sessions.write().await.get_mut(&claims.sid) {
        sess.revoked = true;
    }
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some("logged out".into()),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/me",
    responses((status = 200, body = UserProfileDto))
)]
pub async fn get_me(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<UserProfileDto>, AppError> {
    let user = state
        .users
        .read()
        .await
        .get(&claims.sub)
        .cloned()
        .ok_or_else(|| AppError::not_found("user not found"))?;

    Ok(Json(UserProfileDto {
        user_id: user.user_id,
        email: user.email,
        full_name: user.full_name,
        role: user.role,
        group: user.group,
        two_fa_enabled: user.two_fa_enabled,
        account_mode: "demo".into(),
        compliance_banner:
            "DEMO ONLY — RBI ETP Directions 2025 Compliance Gate Active (No Real Client Money)"
                .into(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/sessions",
    responses((status = 200, body = Vec<SessionDto>))
)]
pub async fn list_sessions(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Vec<SessionDto>>, AppError> {
    let mut out: Vec<SessionDto> = state
        .sessions
        .read()
        .await
        .values()
        .filter(|s| s.user_id == claims.sub && !s.revoked)
        .map(|s| SessionDto {
            session_id: s.session_id.clone(),
            device_name: s.device_name.clone(),
            platform: s.platform.clone(),
            created_at: s.created_at,
            last_seen_at: s.last_seen_at,
            current: s.session_id == claims.sid,
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.last_seen_at));
    Ok(Json(out))
}

#[utoipa::path(
    delete,
    path = "/api/v1/sessions/{id}",
    params(("id" = String, Path, description = "Session ID to revoke")),
    responses((status = 200, body = GenericOkResponse))
)]
pub async fn revoke_session(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Path(id): Path<String>,
) -> Result<Json<GenericOkResponse>, AppError> {
    let mut guard = state.sessions.write().await;
    let sess = guard
        .get_mut(&id)
        .ok_or_else(|| AppError::not_found("session not found"))?;
    if sess.user_id != claims.sub && claims.role != "admin" {
        return Err(AppError::forbidden("cannot revoke another user's session"));
    }
    sess.revoked = true;
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some(format!("session {id} revoked")),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/devices/push-token",
    request_body = RegisterPushTokenRequest,
    responses((status = 200, body = GenericOkResponse))
)]
pub async fn register_push_token(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Json(req): Json<RegisterPushTokenRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    if let Some(sess) = state.sessions.write().await.get_mut(&claims.sid) {
        sess.push_token = Some(req.token);
    }
    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some(format!("push token registered for {}", req.platform)),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/2fa/enroll",
    responses((status = 200, body = EnrollTwoFaResponse))
)]
pub async fn enroll_2fa(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
) -> Result<Json<EnrollTwoFaResponse>, AppError> {
    let secret = totp_rs::Secret::generate_secret();
    let secret_base32 = secret.to_encoded().to_string();

    let mut users = state.users.write().await;
    let user = users
        .get_mut(&claims.sub)
        .ok_or_else(|| AppError::not_found("user not found"))?;
    user.totp_secret_base32 = Some(secret_base32.clone());
    let email = user.email.clone();
    drop(users);

    let otpauth_uri = format!(
        "otpauth://totp/DiinForex:{}?secret={}&issuer=DiinForex",
        email, secret_base32
    );
    Ok(Json(EnrollTwoFaResponse {
        secret_base32,
        otpauth_uri,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/2fa/confirm",
    request_body = ConfirmTwoFaRequest,
    responses((status = 200, body = GenericOkResponse))
)]
pub async fn confirm_2fa(
    State(state): State<Arc<AppState>>,
    AuthUser(claims): AuthUser,
    Json(req): Json<ConfirmTwoFaRequest>,
) -> Result<Json<GenericOkResponse>, AppError> {
    let mut users = state.users.write().await;
    let user = users
        .get_mut(&claims.sub)
        .ok_or_else(|| AppError::not_found("user not found"))?;
    let valid = user
        .totp_secret_base32
        .as_deref()
        .map(|sec| verify_totp(sec, &req.code))
        .unwrap_or(false);
    if !valid {
        return Err(AppError::bad_request(
            "INVALID_2FA_CODE",
            "TOTP verification failed",
        ));
    }
    user.two_fa_enabled = true;
    drop(users);

    state
        .oms
        .append_audit(
            &claims.sub,
            &claims.role,
            "AUTH_2FA_ENABLED",
            "user",
            &claims.sub,
            "{}".into(),
        )
        .await;

    Ok(Json(GenericOkResponse {
        ok: true,
        message: Some("2FA enabled for account".into()),
    }))
}
