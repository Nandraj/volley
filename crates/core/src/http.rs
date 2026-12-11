//! Request resolution and execution. All network and file access lives here (never in the web view).
use crate::model::*;
use crate::secrets::is_sensitive_header;
use crate::vars::VarScope;
use futures_util::StreamExt;
use reqwest::multipart::{Form, Part};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug)]
pub struct RPart {
    pub name: String,
    pub text: Option<String>,
    pub files: Vec<PathBuf>,
    pub content_type: Option<String>,
}

#[derive(Clone, Debug)]
pub enum RBody {
    None,
    Text { text: String, content_type: Option<String> },
    Form(Vec<(String, String)>),
    Multipart(Vec<RPart>),
    File(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Resolved {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: RBody,
    pub missing_vars: Vec<String>,
}

impl Resolved {
    pub fn set_header(&mut self, name: &str, value: &str) {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        self.headers.push((name.to_string(), value.to_string()));
    }
    pub fn has_header(&self, name: &str) -> bool {
        self.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
    }
}

pub fn resolve(req: &Request, scope: &VarScope) -> Result<Resolved, String> {
    if !req.cannot_run.is_empty() {
        return Err(format!("This request cannot run: {}", req.cannot_run.join("; ")));
    }
    let mut missing = Vec::new();
    let mut i = |s: &str| {
        let (t, m) = scope.interpolate(s);
        missing.extend(m);
        t
    };
    let mut url = i(&req.url);
    // path variables (:id) only inside the path part
    let path_start = url.find("://").map(|p| p + 3).unwrap_or(0);
    let path_from = url[path_start..].find('/').map(|p| p + path_start).unwrap_or(url.len());
    let (head, mut path) = (url[..path_from].to_string(), url[path_from..].to_string());
    for pv in req.path_vars.iter().filter(|p| p.enabled) {
        let val = i(&pv.value);
        let needle = format!("/:{}", pv.key);
        let enc = urlencoding::encode(&val).into_owned();
        let mut out = String::new();
        let mut rest = path.as_str();
        while let Some(pos) = rest.find(&needle) {
            let after = &rest[pos + needle.len()..];
            let boundary = after.chars().next().map_or(true, |c| !(c.is_alphanumeric() || c == '_'));
            out.push_str(&rest[..pos]);
            if boundary {
                out.push('/');
                out.push_str(&enc);
            } else {
                out.push_str(&needle);
            }
            rest = after;
        }
        out.push_str(rest);
        path = out;
    }
    url = format!("{head}{path}");
    let qs: Vec<String> = req
        .query
        .iter()
        .filter(|q| q.enabled && !q.key.is_empty())
        .map(|q| format!("{}={}", urlencoding::encode(&i(&q.key)), urlencoding::encode(&i(&q.value))))
        .collect();
    if !qs.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&qs.join("&"));
    }
    let mut headers: Vec<(String, String)> =
        req.headers.iter().filter(|h| h.enabled && !h.key.is_empty()).map(|h| (i(&h.key), i(&h.value))).collect();
    let body = match &req.body {
        Body::None => RBody::None,
        Body::Json { text } => RBody::Text { text: i(text), content_type: Some("application/json".into()) },
        Body::Raw { text, content_type } => RBody::Text { text: i(text), content_type: content_type.clone().or(Some("text/plain".into())) },
        Body::UrlEncoded { fields } => {
            RBody::Form(fields.iter().filter(|f| f.enabled && !f.key.is_empty()).map(|f| (i(&f.key), i(&f.value))).collect())
        }
        Body::FormData { fields } => RBody::Multipart(
            fields
                .iter()
                .filter(|f| f.enabled && !f.key.is_empty())
                .map(|f| RPart {
                    name: i(&f.key),
                    text: if f.kind == "file" { None } else { Some(i(&f.value)) },
                    files: if f.kind == "file" { f.files.iter().map(|p| PathBuf::from(i(p))).collect() } else { vec![] },
                    content_type: f.content_type.clone(),
                })
                .collect(),
        ),
        Body::Binary { path } => match path {
            Some(p) if !p.is_empty() => RBody::File(PathBuf::from(i(p))),
            _ => RBody::None,
        },
        Body::Unsupported { kind, .. } => return Err(format!("unsupported body type: {kind}")),
    };
    if let RBody::Text { content_type: Some(ct), .. } = &body {
        if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
            headers.push(("Content-Type".into(), ct.clone()));
        }
    }
    missing.sort();
    missing.dedup();
    Ok(Resolved { method: req.method.to_uppercase(), url, headers, body, missing_vars: missing })
}

#[derive(Clone, Default)]
pub struct SendOptions {
    pub timeout: Option<Duration>,
    /// Max response bytes retained in memory.
    pub body_cap: usize,
    /// Write the full body to this file as it streams.
    pub spool_to: Option<PathBuf>,
    /// (bytes_sent, total_bytes) upload progress.
    pub progress: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>,
    pub cancel: Option<CancellationToken>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct HttpResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    #[serde(skip)]
    pub body: Vec<u8>,
    pub body_truncated: bool,
    pub size: u64,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SendError {
    /// A local file could not be read: never counted as an HTTP failure.
    File { path: String, message: String },
    Timeout,
    Network(String),
    Cancelled,
    Build(String),
}
impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::File { path, message } => write!(f, "file error: {path}: {message}"),
            SendError::Timeout => write!(f, "timeout"),
            SendError::Network(m) => write!(f, "network error: {m}"),
            SendError::Cancelled => write!(f, "cancelled"),
            SendError::Build(m) => write!(f, "invalid request: {m}"),
        }
    }
}

pub fn build_client(max_idle_per_host: usize, insecure: bool) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("Volley/", env!("CARGO_PKG_VERSION")))
        .pool_max_idle_per_host(max_idle_per_host.max(1))
        .tcp_nodelay(true)
        .danger_accept_invalid_certs(insecure)
        .build()
        .map_err(|e| e.to_string())
}

async fn open_part(path: &PathBuf, counter: Arc<AtomicU64>, total: u64, progress: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>, ct: Option<&str>) -> Result<(Part, u64), SendError> {
    let ferr = |e: std::io::Error| SendError::File { path: path.display().to_string(), message: e.to_string() };
    let file = tokio::fs::File::open(path).await.map_err(ferr)?;
    let meta = file.metadata().await.map_err(ferr)?;
    if !meta.is_file() {
        return Err(SendError::File { path: path.display().to_string(), message: "not a regular file".into() });
    }
    let len = meta.len();
    let stream = ReaderStream::with_capacity(file, 64 * 1024).inspect(move |c| {
        if let Ok(b) = c {
            let sent = counter.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64;
            if let Some(p) = &progress {
                p(sent, total);
            }
        }
    });
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let mime = ct.map(|s| s.to_string()).unwrap_or_else(|| mime_guess::from_path(path).first_or_octet_stream().to_string());
    let part = Part::stream_with_length(reqwest::Body::wrap_stream(stream), len).file_name(name).mime_str(&mime).map_err(|e| SendError::Build(e.to_string()))?;
    Ok((part, len))
}

async fn total_size(r: &Resolved) -> Result<u64, SendError> {
    let mut t = 0;
    let parts: Vec<&PathBuf> = match &r.body {
        RBody::Multipart(ps) => ps.iter().flat_map(|p| p.files.iter()).collect(),
        RBody::File(p) => vec![p],
        _ => vec![],
    };
    for p in parts {
        t += tokio::fs::metadata(p).await.map_err(|e| SendError::File { path: p.display().to_string(), message: e.to_string() })?.len();
    }
    Ok(t)
}

pub async fn send(client: &reqwest::Client, r: &Resolved, o: &SendOptions) -> Result<HttpResponse, SendError> {
    let method = reqwest::Method::from_bytes(r.method.as_bytes()).map_err(|e| SendError::Build(e.to_string()))?;
    let mut rb = client.request(method, &r.url);
    for (k, v) in &r.headers {
        rb = rb.header(k.as_str(), v.as_str());
    }
    let total = total_size(r).await?;
    let counter = Arc::new(AtomicU64::new(0));
    match &r.body {
        RBody::None => {}
        RBody::Text { text, .. } => rb = rb.body(text.clone()),
        RBody::Form(f) => {
            let enc: Vec<String> = f.iter().map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v))).collect();
            if !r.has_header("content-type") {
                rb = rb.header("Content-Type", "application/x-www-form-urlencoded");
            }
            rb = rb.body(enc.join("&"));
        }
        RBody::Multipart(parts) => {
            let mut form = Form::new();
            for p in parts {
                if let Some(t) = &p.text {
                    form = form.text(p.name.clone(), t.clone());
                }
                for f in &p.files {
                    let (part, _) = open_part(f, counter.clone(), total, o.progress.clone(), p.content_type.as_deref()).await?;
                    form = form.part(p.name.clone(), part);
                }
            }
            rb = rb.multipart(form);
        }
        RBody::File(p) => {
            let (_, len) = (0, tokio::fs::metadata(p).await.map_err(|e| SendError::File { path: p.display().to_string(), message: e.to_string() })?.len());
            let file = tokio::fs::File::open(p).await.map_err(|e| SendError::File { path: p.display().to_string(), message: e.to_string() })?;
            let (c, pr) = (counter.clone(), o.progress.clone());
            let stream = ReaderStream::with_capacity(file, 64 * 1024).inspect(move |ch| {
                if let Ok(b) = ch {
                    let sent = c.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64;
                    if let Some(f) = &pr {
                        f(sent, len);
                    }
                }
            });
            if !r.has_header("content-type") {
                rb = rb.header("Content-Type", "application/octet-stream");
            }
            rb = rb.header("Content-Length", len.to_string()).body(reqwest::Body::wrap_stream(stream));
        }
    }
    if let Some(t) = o.timeout {
        rb = rb.timeout(t);
    }
    let started = Instant::now();
    let fut = async {
        let mut resp = rb.send().await.map_err(classify)?;
        let status = resp.status();
        let headers: Vec<(String, String)> = resp.headers().iter().map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
        let mut spool = match &o.spool_to {
            Some(p) => Some(tokio::fs::File::create(p).await.map_err(|e| SendError::File { path: p.display().to_string(), message: e.to_string() })?),
            None => None,
        };
        let (mut body, mut size, mut truncated) = (Vec::new(), 0u64, false);
        while let Some(chunk) = resp.chunk().await.map_err(classify)? {
            size += chunk.len() as u64;
            if let Some(f) = spool.as_mut() {
                let _ = f.write_all(&chunk).await;
            }
            if body.len() < o.body_cap {
                let take = (o.body_cap - body.len()).min(chunk.len());
                body.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    truncated = true;
                }
            } else {
                truncated = true;
            }
        }
        Ok::<_, SendError>(HttpResponse {
            status: status.as_u16(),
            status_text: status.canonical_reason().unwrap_or("").to_string(),
            headers,
            body,
            body_truncated: truncated,
            size,
            duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        })
    };
    match &o.cancel {
        Some(c) => tokio::select! { r = fut => r, _ = c.cancelled() => Err(SendError::Cancelled) },
        None => fut.await,
    }
}

fn classify(e: reqwest::Error) -> SendError {
    if e.is_timeout() {
        SendError::Timeout
    } else if e.is_builder() {
        SendError::Build(e.to_string())
    } else {
        let mut m = e.to_string();
        let mut src = std::error::Error::source(&e);
        while let Some(s) = src {
            m = format!("{m}: {s}");
            src = s.source();
        }
        SendError::Network(m)
    }
}

/// Printable summary of what was sent, with sensitive headers masked.
#[derive(Serialize, serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RequestInfo {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}
pub fn describe(r: &Resolved) -> RequestInfo {
    let body = match &r.body {
        RBody::None => String::new(),
        RBody::Text { text, .. } => text.chars().take(2000).collect(),
        RBody::Form(f) => f.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"),
        RBody::Multipart(p) => p
            .iter()
            .map(|p| match &p.text {
                Some(t) => format!("{}={}", p.name, t),
                None => format!("{}=@{}", p.name, p.files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(",")),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        RBody::File(p) => format!("@{}", p.display()),
    };
    RequestInfo {
        method: r.method.clone(),
        url: r.url.clone(),
        headers: r.headers.iter().map(|(k, v)| (k.clone(), if is_sensitive_header(k) { "***".into() } else { v.clone() })).collect(),
        body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_path_query_and_vars() {
        let mut r = Request { name: "x".into(), url: "http://h:8080/users/:id/x/:idx".into(), ..Default::default() };
        r.path_vars.push(KeyVal::new("id", "a b"));
        r.query.push(KeyVal::new("q", "1 2"));
        r.query.push(KeyVal { enabled: false, ..KeyVal::new("off", "1") });
        let res = resolve(&r, &VarScope::new()).unwrap();
        assert_eq!(res.url, "http://h:8080/users/a%20b/x/:idx?q=1%202");
    }
}
