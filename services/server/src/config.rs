use std::collections::HashMap;
use std::env;
use std::fs;

fn load_dotenv_files() -> HashMap<String, String> {
    let mut map = HashMap::new();
    for path in [".env", ".env.local"] {
        if let Ok(contents) = fs::read_to_string(path) {
            for raw_line in contents.lines() {
                let line = raw_line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let line = line.strip_prefix("export ").unwrap_or(line).trim();
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    let unquoted = val
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                        .unwrap_or(val);
                    if !key.is_empty() {
                        map.insert(key.to_string(), unquoted.to_string());
                    }
                }
            }
        }
    }
    map
}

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
        let dotenv = load_dotenv_files();
        let get_env = |key: &str| env::var(key).ok().or_else(|| dotenv.get(key).cloned());

        let port = get_env("PORT")
            .or_else(|| get_env("SERVER_PORT"))
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8080);
        let default_host = if get_env("PORT").is_some() {
            "0.0.0.0"
        } else {
            "127.0.0.1"
        };
        let host = get_env("SERVER_HOST").unwrap_or_else(|| default_host.to_string());
        let demo_mode_enforced = get_env("DEMO_MODE")
            .map(|v| !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let database_url = get_env("DATABASE_URL").filter(|s| !s.trim().is_empty());
        let jwt_secret = get_env("JWT_SECRET")
            .unwrap_or_else(|| "dev-only-change-me-in-production-32bytes-min".to_string());
        let access_token_ttl_secs = get_env("ACCESS_TOKEN_TTL_SECS")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(900);
        let refresh_token_ttl_secs = get_env("REFRESH_TOKEN_TTL_SECS")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(604_800);
        let stale_quote_ms = get_env("STALE_QUOTE_MS")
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
