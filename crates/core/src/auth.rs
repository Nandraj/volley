//! Token acquisition for the "token endpoint" auth mode, with single-flight refresh.
use crate::http::{self, RBody, Resolved, SendOptions};
use crate::model::*;
use crate::vars::VarScope;
use serde::Serialize;
use serde_json::Value;
use serde_json_path::JsonPath;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct LoginResult {
    pub ok: bool,
    pub status: Option<u16>,
    pub body: String,
    pub headers: Vec<(String, String)>,
    pub token: Option<String>,
    pub expires_in_secs: Option<u64>,
    pub has_refresh_token: bool,
    pub error: Option<String>,
}

#[derive(Default)]
struct State {
    token: Option<String>,
    refresh: Option<String>,
    expires_at: Option<Instant>,
}

pub struct TokenManager {
    cfg: TokenEndpoint,
    scope: VarScope,
    client: reqwest::Client,
    state: Mutex<State>,
    gate: tokio::sync::Mutex<()>,
    refreshes: AtomicU64,
    logins: AtomicU64,
}

fn pick(v: &Value, path: &str) -> Option<Value> {
    let p = JsonPath::parse(path).ok()?;
    p.query(v).first().cloned()
}

impl TokenManager {
    pub fn new(cfg: TokenEndpoint, scope: VarScope, client: reqwest::Client) -> Self {
        TokenManager { cfg, scope, client, state: Mutex::default(), gate: tokio::sync::Mutex::new(()), refreshes: AtomicU64::new(0), logins: AtomicU64::new(0) }
    }
    pub fn header(&self) -> (String, String) {
        (self.cfg.header.clone(), self.cfg.prefix.clone())
    }
    pub fn current(&self) -> Option<String> {
        self.state.lock().unwrap().token.clone()
    }
    /// Number of times the token was re-fetched after the first login.
    pub fn refresh_count(&self) -> u64 {
        self.refreshes.load(Ordering::SeqCst)
    }
    pub fn login_count(&self) -> u64 {
        self.logins.load(Ordering::SeqCst)
    }

    fn build(&self, use_refresh: Option<&str>) -> Resolved {
        let s = &self.scope;
        let mut fields: Vec<(String, String)> = Vec::new();
        if let Some(rt) = use_refresh {
            fields.push(("grant_type".into(), "refresh_token".into()));
            fields.push((self.cfg.refresh_field.clone(), rt.to_string()));
            for f in self.cfg.fields.iter().filter(|f| f.key == "client_id" || f.key == "client_secret") {
                fields.push((f.key.clone(), s.text(&f.value)));
            }
        } else {
            fields = self.cfg.fields.iter().filter(|f| !f.key.is_empty()).map(|f| (f.key.clone(), s.text(&f.value))).collect();
        }
        let mut headers: Vec<(String, String)> = self.cfg.headers.iter().filter(|h| h.enabled).map(|h| (s.text(&h.key), s.text(&h.value))).collect();
        let body = if self.cfg.encoding == "form" {
            RBody::Form(fields)
        } else {
            let m: serde_json::Map<String, Value> = fields.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
            if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
                headers.push(("Content-Type".into(), "application/json".into()));
            }
            RBody::Text { text: Value::Object(m).to_string(), content_type: None }
        };
        Resolved { method: self.cfg.method.to_uppercase(), url: s.text(&self.cfg.url), headers, body, missing_vars: vec![] }
    }

    /// Perform one login (or refresh) call. Does not change shared state.
    pub async fn attempt(&self, use_refresh: Option<&str>) -> (LoginResult, Option<(String, Option<String>, Option<Instant>)>) {
        let req = self.build(use_refresh);
        let opts = SendOptions { timeout: Some(Duration::from_secs(30)), body_cap: 64 * 1024, ..Default::default() };
        match http::send(&self.client, &req, &opts).await {
            Err(e) => (LoginResult { error: Some(e.to_string()), ..Default::default() }, None),
            Ok(resp) => {
                let body = String::from_utf8_lossy(&resp.body).into_owned();
                let mut out = LoginResult { status: Some(resp.status), body: body.clone(), headers: resp.headers.clone(), ..Default::default() };
                if !(200..300).contains(&resp.status) {
                    out.error = Some(format!("login failed with status {}", resp.status));
                    return (out, None);
                }
                let Ok(json) = serde_json::from_str::<Value>(&body) else {
                    out.error = Some("login response is not JSON".into());
                    return (out, None);
                };
                let Some(tok) = pick(&json, &self.cfg.token_path).and_then(|v| v.as_str().map(String::from)) else {
                    out.error = Some(format!("token not found at {}", self.cfg.token_path));
                    return (out, None);
                };
                let exp = self.cfg.expiry_path.as_deref().and_then(|p| pick(&json, p)).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
                let secs = exp.map(|e| {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
                    if e > 1.0e9 { (e - now).max(0.0) as u64 } else { e as u64 }
                });
                let refresh = self.cfg.refresh_token_path.as_deref().and_then(|p| pick(&json, p)).and_then(|v| v.as_str().map(String::from));
                out.ok = true;
                out.token = Some(tok.clone());
                out.expires_in_secs = secs;
                out.has_refresh_token = refresh.is_some();
                (out, Some((tok, refresh, secs.map(|s| Instant::now() + Duration::from_secs(s)))))
            }
        }
    }

    fn store(&self, t: (String, Option<String>, Option<Instant>)) {
        let mut st = self.state.lock().unwrap();
        st.token = Some(t.0);
        if t.1.is_some() {
            st.refresh = t.1;
        }
        st.expires_at = t.2;
    }

    /// Explicit login used by "Test login" and the pre-run check.
    pub async fn login(&self) -> LoginResult {
        let _g = self.gate.lock().await;
        let (res, tok) = self.attempt(None).await;
        if let Some(t) = tok {
            self.store(t);
            self.logins.fetch_add(1, Ordering::SeqCst);
        }
        res
    }

    /// Token for the next call; logs in lazily and renews shortly before expiry.
    pub async fn ensure(&self) -> Result<String, String> {
        {
            let st = self.state.lock().unwrap();
            if let Some(t) = &st.token {
                let fresh = st.expires_at.map_or(true, |e| Instant::now() + Duration::from_secs(3) < e);
                if fresh {
                    return Ok(t.clone());
                }
            }
        }
        let stale = self.current().unwrap_or_default();
        self.renew(&stale).await
    }

    /// Single-flight renewal. `stale` is the token that just failed; if another worker already
    /// replaced it, the new token is returned without another login call.
    pub async fn renew(&self, stale: &str) -> Result<String, String> {
        let _g = self.gate.lock().await;
        {
            let st = self.state.lock().unwrap();
            if let Some(t) = &st.token {
                let fresh = st.expires_at.map_or(true, |e| Instant::now() + Duration::from_secs(3) < e);
                if t != stale && fresh {
                    return Ok(t.clone());
                }
            }
        }
        let had_token = self.current().is_some();
        let rt = self.state.lock().unwrap().refresh.clone();
        let mut result = None;
        if let Some(rt) = rt {
            let (r, t) = self.attempt(Some(&rt)).await;
            if let Some(t) = t {
                result = Some((r, t));
            }
        }
        let (res, t) = match result {
            Some(x) => x,
            None => {
                let (r, t) = self.attempt(None).await;
                match t {
                    Some(t) => (r, t),
                    None => return Err(r.error.unwrap_or_else(|| "login failed".into())),
                }
            }
        };
        let _ = res;
        let tok = t.0.clone();
        self.store(t);
        if had_token {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
        } else {
            self.logins.fetch_add(1, Ordering::SeqCst);
        }
        Ok(tok)
    }
}
