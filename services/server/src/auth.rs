use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use chrono::{DateTime, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use totp_rs::{Algorithm, Secret, TOTP};

#[derive(Debug, Clone)]
pub struct UserRecord {
    pub user_id: String,
    pub email: String,
    pub full_name: String,
    pub password_hash: String,
    pub role: String,
    pub group: String,
    pub two_fa_enabled: bool,
    pub totp_secret_base32: Option<String>,
    pub status: String,
    pub account_id: String,
}

#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub session_id: String,
    pub user_id: String,
    pub device_name: String,
    pub platform: String,
    pub refresh_token_hash: String,
    pub push_token: Option<String>,
    pub revoked: bool,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct TwoFaChallenge {
    pub user_id: String,
    pub device_name: String,
    pub platform: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessClaims {
    pub sub: String,
    pub account_id: String,
    pub role: String,
    pub sid: String,
    pub exp: usize,
    pub iat: usize,
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("password hash failed: {e}"))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn verify_totp(secret_base32: &str, code: &str) -> bool {
    let Ok(secret) = Secret::Encoded(secret_base32.to_string()).to_bytes() else {
        return false;
    };
    let Ok(totp) = TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret,
        Some("DiinForex".to_string()),
        "trader@diin.dev".to_string(),
    ) else {
        return false;
    };
    totp.check_current(code.trim()).unwrap_or(false)
}

pub fn sign_access_token(
    user: &UserRecord,
    session_id: &str,
    secret: &str,
    ttl_secs: u64,
) -> Result<String, String> {
    let now = usize::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
    let exp = now.saturating_add(usize::try_from(ttl_secs).unwrap_or(900));
    let claims = AccessClaims {
        sub: user.user_id.clone(),
        account_id: user.account_id.clone(),
        role: user.role.clone(),
        sid: session_id.to_string(),
        exp,
        iat: now,
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| format!("jwt encode error: {e}"))
}

pub fn verify_access_token(token: &str, secret: &str) -> Result<AccessClaims, String> {
    decode::<AccessClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
    .map(|d| d.claims)
    .map_err(|e| format!("jwt invalid: {e}"))
}
