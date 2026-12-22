use std::env;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub demo_mode_enforced: bool,
    pub database_url: Option<String>,
    pub jwt_secret: String,
    pub access_token_ttl_secs: u64,
    pub refresh_token_ttl_secs: u64,
    pub stale_quote_ms: u64,
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let port = env::var("PORT")
            .ok()
            .or_else(|| env::var("SERVER_PORT").ok())
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8080);
        let default_host = if env::var("PORT").is_ok() {
            "0.0.0.0"
        } else {
            "127.0.0.1"
        };
        let host = env::var("SERVER_HOST").unwrap_or_else(|_| default_host.to_string());
        let demo_mode_enforced = env::var("DEMO_MODE")
            .map(|v| !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let database_url = env::var("DATABASE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let jwt_secret = env::var("JWT_SECRET")
            .unwrap_or_else(|_| "dev-only-change-me-in-production-32bytes-min".to_string());
        let access_token_ttl_secs = env::var("ACCESS_TOKEN_TTL_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(900);
        let refresh_token_ttl_secs = env::var("REFRESH_TOKEN_TTL_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(604_800);
        let stale_quote_ms = env::var("STALE_QUOTE_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(2000);

        Self {
            host,
            port,
            demo_mode_enforced,
            database_url,
            jwt_secret,
            access_token_ttl_secs,
            refresh_token_ttl_secs,
            stale_quote_ms,
        }
    }
}
