//! A small HTTP server with login, token expiry, upload, slow, 400 and 500 routes,
//! plus counters used to verify the load engine.
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Stats {
    pub total: AtomicU64,
    pub in_flight: AtomicU64,
    pub peak_in_flight: AtomicU64,
    pub logins: AtomicU64,
    pub refreshes: AtomicU64,
    pub unauthorized: AtomicU64,
    pub protected_ok: AtomicU64,
    pub uploads: AtomicU64,
    pub upload_names: Mutex<Vec<String>>,
}

pub struct AppState {
    pub stats: Stats,
    tokens: Mutex<HashMap<String, Instant>>,
    refresh_tokens: Mutex<HashMap<String, ()>>,
    ttl: Mutex<u64>,
}

pub struct Server {
    pub addr: SocketAddr,
    pub state: Arc<AppState>,
    _task: tokio::task::JoinHandle<()>,
}
impl Server {
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
}

pub async fn spawn(addr: SocketAddr, token_ttl_secs: u64) -> Server {
    let state = Arc::new(AppState { stats: Stats::default(), tokens: Mutex::default(), refresh_tokens: Mutex::default(), ttl: Mutex::new(token_ttl_secs) });
    let app = Router::new()
        .route("/login", post(login))
        .route("/refresh", post(login))
        .route("/protected", get(protected).post(protected))
        .route("/upload", post(upload))
        .route("/slow", get(slow))
        .route("/status/{code}", get(status).post(status))
        .route("/echo", get(echo).post(echo))
        .route("/stats", get(stats))
        .route("/reset", post(reset))
        .route("/expire", post(expire))
        .route("/ttl/{secs}", post(set_ttl))
        .layer(middleware::from_fn_with_state(state.clone(), track))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    Server { addr, state, _task: task }
}

async fn track(State(s): State<Arc<AppState>>, req: Request<axum::body::Body>, next: Next) -> Response {
    let admin = matches!(req.uri().path(), "/stats" | "/reset" | "/expire") || req.uri().path().starts_with("/ttl");
    if admin {
        return next.run(req).await;
    }
    s.stats.total.fetch_add(1, SeqCst);
    let now = s.stats.in_flight.fetch_add(1, SeqCst) + 1;
    s.stats.peak_in_flight.fetch_max(now, SeqCst);
    let r = next.run(req).await;
    s.stats.in_flight.fetch_sub(1, SeqCst);
    r
}

fn new_token(s: &AppState) -> (String, u64) {
    let ttl = *s.ttl.lock().unwrap();
    let t = format!("tok-{}", uuid::Uuid::new_v4());
    s.tokens.lock().unwrap().insert(t.clone(), Instant::now() + Duration::from_secs(ttl));
    (t, ttl)
}

async fn login(State(s): State<Arc<AppState>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let ct = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
    let text = String::from_utf8_lossy(&body).to_string();
    let f: HashMap<String, String> = if ct.contains("json") {
        serde_json::from_str::<HashMap<String, Value>>(&text).unwrap_or_default().into_iter().map(|(k, v)| (k, v.as_str().map(String::from).unwrap_or(v.to_string()))).collect()
    } else {
        text.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), urlencoding_decode(v))).collect()
    };
    if f.get("grant_type").map(|g| g == "refresh_token").unwrap_or(false) {
        let rt = f.get("refresh_token").cloned().unwrap_or_default();
        if s.refresh_tokens.lock().unwrap().remove(&rt).is_none() {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error": "bad refresh token"}))).into_response();
        }
        s.stats.refreshes.fetch_add(1, SeqCst);
    } else {
        if f.get("username").map(String::as_str) != Some("user") || f.get("password").map(String::as_str) != Some("pass") {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error": "invalid credentials"}))).into_response();
        }
        s.stats.logins.fetch_add(1, SeqCst);
    }
    let (t, ttl) = new_token(&s);
    let rt = format!("ref-{}", uuid::Uuid::new_v4());
    s.refresh_tokens.lock().unwrap().insert(rt.clone(), ());
    Json(json!({"access_token": t, "refresh_token": rt, "expires_in": ttl, "data": {"token": t}})).into_response()
}

fn urlencoding_decode(s: &str) -> String {
    let b = s.replace('+', " ");
    let mut out = Vec::new();
    let bytes = b.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() + 0 && i + 2 <= bytes.len() - 1 + 0 {
            if let Ok(v) = u8::from_str_radix(&b[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn bearer(h: &HeaderMap) -> Option<String> {
    h.get("authorization")?.to_str().ok()?.strip_prefix("Bearer ").map(String::from)
}

fn valid(s: &AppState, h: &HeaderMap) -> bool {
    match bearer(h) {
        Some(t) => s.tokens.lock().unwrap().get(&t).map_or(false, |e| Instant::now() < *e),
        None => false,
    }
}

async fn protected(State(s): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if valid(&s, &h) {
        s.stats.protected_ok.fetch_add(1, SeqCst);
        Json(json!({"ok": true})).into_response()
    } else {
        s.stats.unauthorized.fetch_add(1, SeqCst);
        (StatusCode::UNAUTHORIZED, Json(json!({"error": "unauthorized"}))).into_response()
    }
}

async fn upload(State(s): State<Arc<AppState>>, h: HeaderMap, mut mp: Multipart) -> Response {
    if h.contains_key("x-require-auth") && !valid(&s, &h) {
        s.stats.unauthorized.fetch_add(1, SeqCst);
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let (mut n, mut bytes, mut names, mut fields) = (0u64, 0u64, vec![], serde_json::Map::new());
    while let Ok(Some(mut f)) = mp.next_field().await {
        let name = f.name().unwrap_or("").to_string();
        match f.file_name().map(String::from) {
            Some(fname) => {
                let mut len = 0u64;
                while let Ok(Some(c)) = f.chunk().await {
                    len += c.len() as u64;
                }
                n += 1;
                bytes += len;
                names.push(fname);
            }
            None => {
                fields.insert(name, Value::String(f.text().await.unwrap_or_default()));
            }
        }
    }
    s.stats.uploads.fetch_add(n, SeqCst);
    s.stats.upload_names.lock().unwrap().extend(names.clone());
    Json(json!({"files": n, "bytes": bytes, "names": names, "fields": fields})).into_response()
}

#[derive(Deserialize)]
struct SlowQ {
    ms: Option<u64>,
}
async fn slow(Query(q): Query<SlowQ>) -> Response {
    tokio::time::sleep(Duration::from_millis(q.ms.unwrap_or(1000))).await;
    Json(json!({"slept": q.ms.unwrap_or(1000)})).into_response()
}
async fn status(Path(code): Path<u16>) -> Response {
    (StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST), Json(json!({"status": code}))).into_response()
}
async fn echo(h: HeaderMap, body: axum::body::Bytes) -> Response {
    let hs: HashMap<String, String> = h.iter().map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string())).collect();
    Json(json!({"headers": hs, "body": String::from_utf8_lossy(&body)})).into_response()
}
async fn stats(State(s): State<Arc<AppState>>) -> Json<Value> {
    let st = &s.stats;
    Json(json!({"total": st.total.load(SeqCst), "inFlight": st.in_flight.load(SeqCst), "peakInFlight": st.peak_in_flight.load(SeqCst), "logins": st.logins.load(SeqCst),
        "refreshes": st.refreshes.load(SeqCst), "unauthorized": st.unauthorized.load(SeqCst), "protectedOk": st.protected_ok.load(SeqCst), "uploads": st.uploads.load(SeqCst)}))
}
async fn reset(State(s): State<Arc<AppState>>) -> &'static str {
    let st = &s.stats;
    for a in [&st.total, &st.in_flight, &st.peak_in_flight, &st.logins, &st.refreshes, &st.unauthorized, &st.protected_ok, &st.uploads] {
        a.store(0, SeqCst);
    }
    st.upload_names.lock().unwrap().clear();
    "ok"
}
/// Invalidate every issued access token (simulates expiry mid-run).
async fn expire(State(s): State<Arc<AppState>>) -> &'static str {
    s.tokens.lock().unwrap().clear();
    "ok"
}
async fn set_ttl(State(s): State<Arc<AppState>>, Path(secs): Path<u64>) -> &'static str {
    *s.ttl.lock().unwrap() = secs;
    "ok"
}
