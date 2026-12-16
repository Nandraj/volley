use crate::prep::*;
use crate::state::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::sync::mpsc;
use volley_core::http::RBody;
use volley_core::*;
use volley_load::files::{self, ScanOpts};
use volley_load::log::{LogBuffer, LogLine};
use volley_load::stats::Snapshot;
use volley_load::{ActiveAuth, LoadConfig, ReplayCall, Target};
use volley_storage::runs::{self, RowQuery};

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LoadArgs {
    pub request: Request,
    pub collection_id: Option<String>,
    pub env_id: Option<String>,
    pub config: LoadConfig,
    pub name: Option<String>,
    /// Re-run only the failed calls of this earlier run.
    pub replay_run_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preflight {
    pub target_error: Option<String>,
    pub method: String,
    pub url: String,
    pub auth: String,
    pub scan_found: Option<u64>,
    pub scan_bytes: Option<u64>,
    pub scan_error: Option<String>,
    pub shortage: Option<files::Shortage>,
    pub warnings: Vec<String>,
    pub limits: volley_load::system::SystemLimits,
    pub missing_vars: Vec<String>,
}

fn setting_flag(s: &Inner, k: &str) -> bool {
    s.db.lock().unwrap().kv_get(k).ok().flatten().as_deref() == Some("true")
}

#[tauri::command]
pub async fn load_preflight(s: S<'_>, args: LoadArgs) -> Result<Preflight, String> {
    let inner: Arc<Inner> = s.inner().clone();
    let insecure = setting_flag(&inner, "insecureTls");
    let c = &args.config;
    let per = c.files.as_ref().map(|f| f.per_call as u64).unwrap_or(0);
    let mut out = Preflight { target_error: None, method: args.request.method.clone(), url: args.request.url.clone(), auth: String::new(), scan_found: None, scan_bytes: None, scan_error: None, shortage: None, warnings: vec![], limits: volley_load::system::limits(), missing_vars: vec![] };
    if c.concurrency == 0 || c.total == 0 || c.concurrency as u64 > c.total {
        out.target_error = Some("Concurrent calls must satisfy 1 ≤ C ≤ N.".into());
    }
    match prepare(&inner, &args.request, args.collection_id.as_deref(), args.env_id.as_deref(), true, insecure) {
        Err(e) => out.target_error = out.target_error.take().or(Some(e)),
        Ok(p) => {
            out.auth = p.auth_label.clone();
            out.url = p.resolved.url.clone();
            out.missing_vars = p.resolved.missing_vars.clone();
            if c.files.is_some() && !matches!(p.resolved.body, RBody::Multipart(_) | RBody::File(_)) {
                out.target_error = out.target_error.take().or(Some("File-based runs need a request with a form-data or binary body.".into()));
            }
            if per > 1 && matches!(p.resolved.body, RBody::File(_)) {
                out.target_error = out.target_error.take().or(Some("A binary body can carry only one file per call.".into()));
            }
        }
    }
    if let Some(f) = &c.files {
        let opts = ScanOpts { dir: f.dir.clone(), recursive: f.recursive, extensions: f.extensions.clone() };
        match tokio::task::spawn_blocking(move || files::scan(&opts)).await.map_err(err)? {
            Ok(list) => {
                out.scan_found = Some(list.len() as u64);
                out.scan_bytes = Some(list.iter().map(|x| x.size).sum());
                out.shortage = files::shortage(list.len() as u64, c.total, per);
            }
            Err(e) => out.scan_error = Some(e.to_string()),
        }
    }
    out.warnings = volley_load::system::warnings(c.concurrency as u64, per);
    Ok(out)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Tick {
    pub run_id: String,
    pub snapshot: Snapshot,
    pub lines: Vec<LogLine>,
    pub dropped_lines: u64,
    pub paused: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartErr {
    pub message: String,
    pub login: Option<volley_core::auth::LoginResult>,
}
impl From<String> for StartErr {
    fn from(message: String) -> Self {
        StartErr { message, login: None }
    }
}

/// Remove secrets from a request before it is stored in run settings.
fn scrubbed(req: &Request) -> Request {
    let mut r = req.clone();
    match &mut r.auth {
        Auth::Bearer { token, .. } => *token = Secret::default(),
        Auth::TokenEndpoint(t) => {
            for f in t.fields.iter_mut().filter(|f| f.secret) {
                f.value.clear();
                f.secret_ref = None;
            }
        }
        _ => {}
    }
    for h in r.headers.iter_mut() {
        if volley_core::secrets::is_sensitive_header(&h.key) {
            h.value = String::new();
        }
    }
    r
}

#[tauri::command]
pub async fn load_start(app: tauri::AppHandle, s: S<'_>, mut args: LoadArgs) -> Result<String, StartErr> {
    let inner: Arc<Inner> = s.inner().clone();
    if let Some(a) = inner.active.lock().unwrap().as_ref() {
        if !a.run.is_finished() {
            return Err("A run is already in progress. Stop it first.".to_string().into());
        }
    }
    let insecure = setting_flag(&inner, "insecureTls");
    let body_cap: usize = inner.db.lock().unwrap().kv_get("responseStoreCap").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(4096);
    args.config.body_cap = body_cap;
    args.config.insecure = insecure;
    let p = prepare(&inner, &args.request, args.collection_id.as_deref(), args.env_id.as_deref(), true, insecure)?;
    let mut scanned = vec![];
    let mut replay = None;
    if let Some(prev) = &args.replay_run_id {
        let rows = {
            let db = inner.db.lock().unwrap();
            runs::failed_rows(&db.conn, prev).map_err(err)?
        };
        if rows.is_empty() {
            return Err("The earlier run has no failed calls to retry.".to_string().into());
        }
        replay = Some(rows.into_iter().map(|r| ReplayCall { call_no: r.call_no as u64, files: r.files }).collect::<Vec<_>>());
        args.config.total = replay.as_ref().unwrap().len() as u64;
        args.config.concurrency = args.config.concurrency.min(args.config.total as u32).max(1);
    } else if let Some(f) = args.config.files.as_mut() {
        if !matches!(p.resolved.body, RBody::Multipart(_) | RBody::File(_)) {
            return Err("File-based runs need a request with a form-data or binary body.".to_string().into());
        }
        let opts = ScanOpts { dir: f.dir.clone(), recursive: f.recursive, extensions: f.extensions.clone() };
        scanned = tokio::task::spawn_blocking(move || files::scan(&opts)).await.map_err(err)?.map_err(|e| e.to_string())?;
        if f.seed.is_none() {
            f.seed = Some(rand_seed());
        }
    }
    volley_load::system::raise_open_files(65_536);
    let run_id = new_id();
    let log_path = inner.data_dir.join("runs").join(format!("{run_id}.log.jsonl"));
    let log = Arc::new(LogBuffer::new(Some(&log_path), 20_000));
    let now_ms = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    // ---- login once, before the run
    if let ActiveAuth::Dynamic(tm) = &p.auth {
        let r = tm.login().await;
        let mut r2 = r.clone();
        r2.body = volley_core::secrets::mask(&r2.body, &p.mask);
        log.push(LogLine { ts_ms: now_ms(), event: "login".into(), status: r.status, message: Some(if r.ok { "Login succeeded; token shared by all workers".into() } else { r2.error.clone().unwrap_or_else(|| "Login failed".into()) }), ..Default::default() });
        if !r.ok {
            return Err(StartErr { message: format!("Login failed{}. The run was not started.", r2.status.map(|s| format!(" with status {s}")).unwrap_or_default()), login: Some(r2) });
        }
    }
    let name = args.name.clone().unwrap_or_else(|| format!("{} {}", args.request.method, args.request.name));
    let settings = serde_json::json!({ "request": scrubbed(&args.request), "collectionId": args.collection_id, "envId": args.env_id, "config": args.config, "target": {"method": p.resolved.method, "url": volley_core::secrets::mask(&p.resolved.url, &p.mask)}, "auth": p.auth_label, "replayOf": args.replay_run_id });
    {
        let db = inner.db.lock().unwrap();
        runs::create_run(&db.conn, &run_id, &name, now_ms(), &settings).map_err(err)?;
    }
    let (tx, rx) = mpsc::channel(10_000);
    let writer = volley_load::spawn_row_writer(inner.db_path.clone(), run_id.clone(), rx);
    let target = Target { base: p.resolved, auth: p.auth, mask: p.mask };
    let run = match volley_load::start(args.config.clone(), target, scanned, replay, tx, log.clone()) {
        Ok(r) => Arc::new(r),
        Err(e) => {
            let db = inner.db.lock().unwrap();
            let _ = runs::delete_run(&db.conn, &run_id);
            return Err(e.into());
        }
    };
    *inner.active.lock().unwrap() = Some(ActiveRun { id: run_id.clone(), run: run.clone() });
    // ---- supervisor: UI updates every 200 ms, then finalise
    let rid = run_id.clone();
    let app2 = app.clone();
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_millis(200));
        let mut n = 0u64;
        let waiter = { let r = run.clone(); async move { r.wait().await } };
        tokio::pin!(waiter);
        let result = loop {
            tokio::select! {
                res = &mut waiter => break res,
                _ = iv.tick() => {
                    n += 1;
                    let mut snap = run.stats.snapshot();
                    if n % 5 != 0 { snap.series.clear(); }
                    let (lines, dropped) = run.log.drain(400);
                    let _ = app2.emit("load:tick", Tick { run_id: rid.clone(), snapshot: snap, lines, dropped_lines: dropped, paused: run.is_paused() });
                }
            }
        };
        let _ = writer.await;
        if let Some(res) = result {
            let (lines, dropped) = run.log.drain(400);
            let _ = app2.emit("load:tick", Tick { run_id: rid.clone(), snapshot: res.summary.clone(), lines, dropped_lines: dropped, paused: false });
            let summary = serde_json::to_value(&res).unwrap_or_default();
            if let Some(inner) = app2.try_state::<Arc<Inner>>() {
                let db = inner.db.lock().unwrap();
                let _ = runs::finish_run(&db.conn, &rid, now_ms(), &res.state, &summary);
            }
            let _ = app2.emit("load:done", serde_json::json!({"runId": rid, "result": res}));
        }
    });
    Ok(run_id)
}

fn rand_seed() -> u64 {
    uuid::Uuid::new_v4().as_u128() as u64
}

#[tauri::command]
pub fn load_pause(s: S) {
    if let Some(a) = s.active.lock().unwrap().as_ref() {
        a.run.pause();
    }
}
#[tauri::command]
pub fn load_resume(s: S) {
    if let Some(a) = s.active.lock().unwrap().as_ref() {
        a.run.resume();
    }
}
#[tauri::command]
pub fn load_stop(s: S) {
    if let Some(a) = s.active.lock().unwrap().as_ref() {
        a.run.stop();
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadState {
    pub run_id: String,
    pub snapshot: Snapshot,
    pub paused: bool,
    pub finished: bool,
}
#[tauri::command]
pub fn load_state(s: S) -> Option<LoadState> {
    let g = s.active.lock().unwrap();
    g.as_ref().map(|a| LoadState { run_id: a.id.clone(), snapshot: a.run.stats.snapshot(), paused: a.run.is_paused(), finished: a.run.is_finished() })
}

#[tauri::command]
pub fn runs_list(s: S) -> Result<Vec<runs::RunMeta>, String> {
    runs::list_runs(&s.db.lock().unwrap().conn).map_err(err)
}
#[tauri::command]
pub fn run_get(s: S, run_id: String) -> Result<Option<runs::RunMeta>, String> {
    runs::get_run(&s.db.lock().unwrap().conn, &run_id).map_err(err)
}

#[derive(Serialize)]
pub struct RowsOut {
    pub rows: Vec<runs::RunRow>,
    pub total: i64,
}
#[tauri::command]
pub fn run_rows(s: S, run_id: String, query: RowQuery) -> Result<RowsOut, String> {
    let (rows, total) = runs::rows_page(&s.db.lock().unwrap().conn, &run_id, &query).map_err(err)?;
    Ok(RowsOut { rows, total })
}
#[tauri::command]
pub fn run_delete(s: S, run_id: String) -> Result<(), String> {
    if s.active.lock().unwrap().as_ref().map_or(false, |a| a.id == run_id && !a.run.is_finished()) {
        return Err("Stop the run before deleting it.".into());
    }
    runs::delete_run(&s.db.lock().unwrap().conn, &run_id).map_err(err)?;
    let _ = std::fs::remove_file(s.data_dir.join("runs").join(format!("{run_id}.log.jsonl")));
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunExportArgs {
    pub run_id: String,
    /// csv | json | summary
    pub format: String,
    pub query: Option<RowQuery>,
    pub path: String,
}
#[tauri::command]
pub fn run_export(s: S, args: RunExportArgs) -> Result<u64, String> {
    // export from a separate connection so the UI database lock is not held
    let db = volley_storage::Db::open(&s.db_path).map_err(err)?;
    let meta = runs::get_run(&db.conn, &args.run_id).map_err(err)?.ok_or("run not found")?;
    let file = std::fs::File::create(&args.path).map_err(|e| format!("Cannot write the file: {e}"))?;
    let mut w = std::io::BufWriter::new(file);
    let q = args.query.unwrap_or_default();
    let q = RowQuery { limit: i64::MAX, offset: 0, ..q };
    use std::io::Write;
    let n = match args.format.as_str() {
        "csv" => volley_load::export::export_csv(&db.conn, &args.run_id, &q, &mut w)?,
        "json" => volley_load::export::export_json(&db.conn, &meta, &q, &mut w)?,
        "summary" => {
            volley_load::export::export_summary_csv(&meta, &mut w)?;
            0
        }
        f => return Err(format!("unknown format {f}")),
    };
    w.flush().map_err(err)?;
    Ok(n)
}
