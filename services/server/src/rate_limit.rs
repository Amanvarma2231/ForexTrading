use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use forex_protocol::ApiErrorEnvelope;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Debug, Clone)]
struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

#[derive(Clone)]
pub struct RateLimiter {
    buckets: Arc<Mutex<HashMap<String, Bucket>>>,
    capacity: f64,
    refill_per_sec: f64,
}

impl RateLimiter {
    pub fn new(capacity: u32, refill_per_sec: u32) -> Self {
        Self {
            buckets: Arc::new(Mutex::new(HashMap::new())),
            capacity: f64::from(capacity),
            refill_per_sec: f64::from(refill_per_sec),
        }
    }

    pub async fn allow(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut guard = self.buckets.lock().await;
        let entry = guard.entry(key.to_string()).or_insert(Bucket {
            tokens: self.capacity,
            last_refill: now,
        });
        let elapsed = now.duration_since(entry.last_refill).as_secs_f64();
        entry.tokens = (entry.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        entry.last_refill = now;
        if entry.tokens >= 1.0 {
            entry.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

pub async fn rate_limit_middleware(
    axum::extract::State(limiter): axum::extract::State<RateLimiter>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let key = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| "local-client".to_string());

    let path = req.uri().path().to_string();
    // Apply strict burst limits to mutating/auth endpoints; skip read-only market polling
    let should_limit = path.contains("/auth/") || (req.method() != axum::http::Method::GET);
    if should_limit && !limiter.allow(&format!("{key}:{path}")).await {
        let req_id = format!("req_{}", Uuid::new_v4().simple());
        let env = ApiErrorEnvelope::new(
            "RATE_LIMIT_EXCEEDED",
            "Too many requests; please back off briefly",
            req_id,
        );
        return (StatusCode::TOO_MANY_REQUESTS, Json(env)).into_response();
    }

    next.run(req).await
}
