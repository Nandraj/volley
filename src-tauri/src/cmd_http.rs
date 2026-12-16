use crate::prep::*;
use crate::state::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::Emitter;
use tokio_util::sync::CancellationToken;
use volley_core::assertions::{self, AssertionResult, ResponseView};
use volley_core::http::{self, RequestInfo, SendError, SendOptions};
use volley_core::*;

async fn setting(s: &Arc<Inner>, k: &str) -> Option<String> {
    s.db.lock().unwrap().kv_get(k).ok().flatten()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendArgs {
    pub request: Request,
    pub collection_id: Option<String>,
    pub env_id: Option<String>,
    pub send_id: String,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// Keep this response in the request's stored history.
    #[serde(default)]
    pub keep: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseView2 {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub body_truncated: bool,
    pub is_binary: bool,
    pub size: u64,
    pub duration_ms: f64,
    pub assertions: Vec<AssertionResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub response: Option<ResponseView2>,
    pub error: Option<String>,
    pub error_kind: Option<String>,
    pub request: Option<RequestInfo>,
    pub missing_vars: Vec<String>,
    pub auth: String,
    /// Row id in the stored response history, when the response was kept.
    pub stored_id: Option<i64>,
}

fn view(r: &http::HttpResponse, asserts: &[Assertion]) -> ResponseView2 {
    let (body, bin) = match std::str::from_utf8(&r.body) {
        Ok(t) => (t.to_string(), false),
        Err(e) if e.valid_up_to() + 4 >= r.body.len() && r.body_truncated => (String::from_utf8_lossy(&r.body[..e.valid_up_to()]).into_owned(), false),
        Err(_) => (String::new(), true),
    };
    let results = assertions::evaluate(asserts, &ResponseView { status: r.status, headers: &r.headers, body: &r.body, duration_ms: r.duration_ms });
    ResponseView2 { status: r.status, status_text: r.status_text.clone(), headers: r.headers.clone(), body, body_truncated: r.body_truncated, is_binary: bin, size: r.size, duration_ms: r.duration_ms, assertions: results }
}

fn err_kind(e: &SendError) -> &'static str {
    match e {
        SendError::File { .. } => "file",
        SendError::Timeout => "timeout",
        SendError::Cancelled => "cancelled",
        SendError::Network(_) => "network",
        SendError::Build(_) => "invalid",
    }
}

#[tauri::command]
pub async fn send_request(app: tauri::AppHandle, s: S<'_>, args: SendArgs) -> Result<SendResult, String> {
    let inner: Arc<Inner> = s.inner().clone();
    let insecure = setting(&inner, "insecureTls").await.as_deref() == Some("true");
    let cap: usize = setting(&inner, "responseViewCap").await.and_then(|v| v.parse().ok()).unwrap_or(10 * 1024 * 1024);
    let mut prepared = match prepare(&inner, &args.request, args.collection_id.as_deref(), args.env_id.as_deref(), false, insecure) {
        Ok(p) => p,
        Err(e) => return Ok(SendResult { response: None, error: Some(e), error_kind: Some("invalid".into()), request: None, missing_vars: vec![], auth: String::new(), stored_id: None }),
    };
    let info = http::describe(&prepared.resolved);
    let cancel = CancellationToken::new();
    inner.sends.lock().unwrap().insert(args.send_id.clone(), cancel.clone());
    let spool = inner.data_dir.join("cache").join(format!("resp_{}", args.send_id));
    let last = Arc::new(AtomicU64::new(0));
    let (a2, sid) = (app.clone(), args.send_id.clone());
    let progress: Arc<dyn Fn(u64, u64) + Send + Sync> = Arc::new(move |sent, total| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        if now - last.load(Ordering::Relaxed) > 60 || sent >= total {
            last.store(now, Ordering::Relaxed);
            let _ = a2.emit("send:progress", serde_json::json!({"sendId": sid, "sent": sent, "total": total}));
        }
    });
    let opts = SendOptions { timeout: Some(Duration::from_millis(args.timeout_ms.unwrap_or(60_000))), body_cap: cap, spool_to: Some(spool.clone()), progress: Some(progress), cancel: Some(cancel) };
    let client = http::build_client(4, insecure)?;
    let res = execute(&client, &mut prepared, &opts).await;
    inner.sends.lock().unwrap().remove(&args.send_id);
    let missing = prepared.resolved.missing_vars.clone();
    let masked = |m: String| volley_core::secrets::mask(&m, &prepared.mask);
    let out = match res {
        Ok(r) => {
            inner.spools.lock().unwrap().insert(args.send_id.clone(), spool);
            let v = view(&r, &args.request.assertions);
            let doc = serde_json::to_value(&args.request).unwrap_or_default();
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
            let _ = inner.db.lock().unwrap().add_history(ts, &args.request.method, &args.request.url, Some(r.status), r.duration_ms, &strip_secrets(doc));
            let mut out = SendResult { response: Some(v), error: None, error_kind: None, request: Some(info), missing_vars: missing, auth: prepared.auth_label, stored_id: None };
            if args.keep {
                let limit: i64 = setting(&inner, "responseHistoryLimit").await.and_then(|v| v.parse().ok()).unwrap_or(50);
                let doc = serde_json::to_value(&out).unwrap_or_default();
                out.stored_id = inner.db.lock().unwrap().add_response(&args.request.id, ts, &doc, limit).ok();
            }
            out
        }
        Err(e) => {
            let _ = std::fs::remove_file(&spool);
            SendResult { response: None, error_kind: Some(err_kind(&e).into()), error: Some(masked(e.to_string())), request: Some(info), missing_vars: missing, auth: prepared.auth_label, stored_id: None }
        }
    };
    Ok(out)
}

/// History keeps requests but never auth secrets.
fn strip_secrets(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(a) = v.get_mut("auth") {
        if a.get("type").and_then(|t| t.as_str()) == Some("bearer") {
            a["token"] = serde_json::json!({"value": ""});
        }
        if let Some(fs) = a.get_mut("fields").and_then(|f| f.as_array_mut()) {
            for f in fs {
                if f.get("secret").and_then(|x| x.as_bool()) == Some(true) {
                    f["value"] = "".into();
                    f.as_object_mut().map(|o| o.remove("secretRef"));
                }
            }
        }
    }
    v
}

#[tauri::command]
pub fn cancel_send(s: S, send_id: String) {
    if let Some(c) = s.sends.lock().unwrap().get(&send_id) {
        c.cancel();
    }
}

#[tauri::command]
pub fn save_response(s: S, send_id: String, path: String) -> Result<u64, String> {
    let src = s.spools.lock().unwrap().get(&send_id).cloned().ok_or("The response is no longer available.")?;
    std::fs::copy(src, path).map_err(err)
}

// ---------- run all ----------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunAllArgs {
    pub collection_id: String,
    pub folder_id: Option<String>,
    pub env_id: Option<String>,
    pub report_id: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ReportItem {
    pub request_id: String,
    pub name: String,
    pub path: String,
    pub method: String,
    pub url: String,
    /// passed | failed | no-assertions | error | cannot-run
    pub outcome: String,
    pub status: Option<u16>,
    pub duration_ms: Option<f64>,
    pub error: Option<String>,
    pub assertions: Vec<AssertionResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub items: Vec<ReportItem>,
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    pub no_assertions: usize,
    pub cannot_run: usize,
    pub cancelled: bool,
    pub duration_ms: f64,
}

#[tauri::command]
pub async fn run_all(app: tauri::AppHandle, s: S<'_>, args: RunAllArgs) -> Result<Report, String> {
    let inner: Arc<Inner> = s.inner().clone();
    let col = load_collection(&inner, &args.collection_id)?.ok_or("collection not found")?;
    let nodes: &[Node] = match &args.folder_id {
        Some(f) => &col.find_folder(f).ok_or("folder not found")?.children,
        None => &col.children,
    };
    // flatten with paths
    fn flat(n: &[Node], prefix: &str, out: &mut Vec<(String, Request)>) {
        for x in n {
            match x {
                Node::Request(r) => out.push((format!("{prefix}{}", r.name), r.clone())),
                Node::Folder(f) => flat(&f.children, &format!("{prefix}{} / ", f.name), out),
            }
        }
    }
    let mut list = vec![];
    flat(nodes, "", &mut list);
    let insecure = setting(&inner, "insecureTls").await.as_deref() == Some("true");
    let cancel = CancellationToken::new();
    inner.sends.lock().unwrap().insert(args.report_id.clone(), cancel.clone());
    let client = http::build_client(4, insecure)?;
    let started = std::time::Instant::now();
    let mut items: Vec<ReportItem> = vec![];
    let total = list.len();
    for (i, (path, req)) in list.into_iter().enumerate() {
        if cancel.is_cancelled() {
            break;
        }
        let mut item = ReportItem { request_id: req.id.clone(), name: req.name.clone(), path, method: req.method.clone(), url: req.url.clone(), outcome: "error".into(), status: None, duration_ms: None, error: None, assertions: vec![] };
        match prepare(&inner, &req, Some(&args.collection_id), args.env_id.as_deref(), false, insecure) {
            Err(e) => {
                item.outcome = if req.cannot_run.is_empty() && !e.contains("authentication") { "error" } else { "cannot-run" }.into();
                item.error = Some(e);
            }
            Ok(mut p) => {
                let opts = SendOptions { timeout: Some(Duration::from_secs(60)), body_cap: 5 * 1024 * 1024, cancel: Some(cancel.clone()), ..Default::default() };
                match execute(&client, &mut p, &opts).await {
                    Ok(r) => {
                        let v = view(&r, &req.assertions);
                        item.status = Some(r.status);
                        item.duration_ms = Some(r.duration_ms);
                        item.outcome = if v.assertions.is_empty() {
                            "no-assertions"
                        } else if v.assertions.iter().all(|a| a.passed) {
                            "passed"
                        } else {
                            "failed"
                        }
                        .into();
                        item.assertions = v.assertions;
                    }
                    Err(SendError::Cancelled) => break,
                    Err(e) => item.error = Some(volley_core::secrets::mask(&e.to_string(), &p.mask)),
                }
            }
        }
        let _ = app.emit("report:progress", serde_json::json!({"reportId": args.report_id, "index": i + 1, "total": total, "item": item}));
        items.push(item);
    }
    inner.sends.lock().unwrap().remove(&args.report_id);
    let count = |o: &str| items.iter().filter(|i| i.outcome == o).count();
    Ok(Report { passed: count("passed"), failed: count("failed"), errors: count("error"), no_assertions: count("no-assertions"), cannot_run: count("cannot-run"), cancelled: cancel.is_cancelled(), duration_ms: started.elapsed().as_secs_f64() * 1000.0, items })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginArgs {
    pub config: TokenEndpoint,
    pub collection_id: Option<String>,
    pub env_id: Option<String>,
}

#[tauri::command]
pub async fn test_login(s: S<'_>, args: LoginArgs) -> Result<volley_core::auth::LoginResult, String> {
    let inner: Arc<Inner> = s.inner().clone();
    let col = match &args.collection_id {
        Some(id) => load_collection(&inner, id)?,
        None => None,
    };
    let env = match &args.env_id {
        Some(id) => load_env(&inner, id)?,
        None => None,
    };
    let shared = shared_vars(&inner);
    let scope = volley_core::vars::VarScope::build(env.as_ref(), &[], col.as_ref()).with_globals(&shared.0).with_vault(&shared.1);
    let insecure = setting(&inner, "insecureTls").await.as_deref() == Some("true");
    let tm = volley_core::auth::TokenManager::new(args.config.clone(), scope, http::build_client(2, insecure)?);
    let mut r = tm.login().await;
    let mut mask: Vec<String> = args.config.fields.iter().filter(|f| f.secret).map(|f| f.value.clone()).collect();
    mask.extend(shared.1.iter().map(|v| v.value.clone()));
    mask.retain(|m| !m.is_empty());
    r.body = volley_core::secrets::mask(&r.body, &mask);
    Ok(r)
}

#[tauri::command]
pub fn curl_parse(text: String) -> Result<Request, String> {
    volley_core::curl::parse(&text)
}
#[tauri::command]
pub fn curl_export(request: Request) -> String {
    volley_core::curl::export(&request)
}
