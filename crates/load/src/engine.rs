//! The run loop: keeps C calls in flight until N are done.
use crate::files::{FileInfo, FilePlan};
use crate::log::{LogBuffer, LogDetail, LogLine};
use crate::stats::{Kind, Outcome, Snapshot, Stats};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use volley_core::auth::TokenManager;
use volley_core::http::{self, RBody, RPart, Resolved, SendError, SendOptions};
use volley_storage::runs::RunRow;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileSettings {
    pub dir: String,
    #[serde(default)]
    pub recursive: bool,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default = "one")]
    pub per_call: usize,
    #[serde(default = "field")]
    pub field_name: String,
    #[serde(default)]
    pub seed: Option<u64>,
    /// The user chose to reuse files (reshuffle after each full pass).
    #[serde(default)]
    pub repeat: bool,
}
fn one() -> usize {
    1
}
fn field() -> String {
    "file".into()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LoadConfig {
    pub total: u64,
    pub concurrency: u32,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub ramp_up_ms: u64,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default)]
    pub max_rps: Option<f64>,
    /// Percent (0-100).
    #[serde(default)]
    pub stop_error_rate: Option<f64>,
    #[serde(default = "min_calls")]
    pub min_calls_for_error_rate: u64,
    #[serde(default)]
    pub files: Option<FileSettings>,
    #[serde(default = "cap")]
    pub body_cap: usize,
    #[serde(default)]
    pub insecure: bool,
}
fn min_calls() -> u64 {
    20
}
fn cap() -> usize {
    4096
}

#[derive(Clone)]
pub enum ActiveAuth {
    None,
    Static { header: String, value: String },
    Dynamic(Arc<TokenManager>),
}

#[derive(Clone)]
pub struct Target {
    pub base: Resolved,
    pub auth: ActiveAuth,
    /// Secret strings to mask in log text.
    pub mask: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ReplayCall {
    pub call_no: u64,
    pub files: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    /// completed | stopped | error_rate
    pub state: String,
    pub reason: Option<String>,
    pub seed: Option<u64>,
    pub summary: Snapshot,
}

pub struct Run {
    pub stats: Arc<Stats>,
    pub log: Arc<LogBuffer>,
    pub seed: Option<u64>,
    pause: watch::Sender<bool>,
    cancel: CancellationToken,
    join: Mutex<Option<tokio::task::JoinHandle<RunResult>>>,
    finished: Arc<std::sync::atomic::AtomicBool>,
}

impl Run {
    pub fn pause(&self) {
        self.stats.set_paused(true);
        let _ = self.pause.send(true);
    }
    pub fn resume(&self) {
        self.stats.set_paused(false);
        let _ = self.pause.send(false);
    }
    pub fn is_paused(&self) -> bool {
        *self.pause.borrow()
    }
    /// Cancel in-flight calls; partial results are kept.
    pub fn stop(&self) {
        let _ = self.pause.send(false);
        self.cancel.cancel();
    }
    pub fn is_finished(&self) -> bool {
        self.finished.load(SeqCst)
    }
    pub async fn wait(&self) -> Option<RunResult> {
        let j = self.join.lock().unwrap().take()?;
        j.await.ok()
    }
}

struct Limiter {
    interval: Duration,
    next: tokio::sync::Mutex<Instant>,
}
impl Limiter {
    async fn acquire(&self) {
        let at = {
            let mut n = self.next.lock().await;
            let t = (*n).max(Instant::now());
            *n = t + self.interval;
            t
        };
        tokio::time::sleep_until(at.into()).await;
    }
}

struct Ctx {
    cfg: LoadConfig,
    n: u64,
    target: Target,
    client: reqwest::Client,
    next: AtomicU64,
    stats: Arc<Stats>,
    log: Arc<LogBuffer>,
    plan: Option<FilePlan>,
    replay: Option<Vec<ReplayCall>>,
    limiter: Option<Limiter>,
    cancel: CancellationToken,
    pause: watch::Receiver<bool>,
    rows: mpsc::Sender<RunRow>,
    reason: Mutex<Option<String>>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Start a run. `files` is the already-scanned list when `cfg.files` is set (ignored for replays).
pub fn start(cfg: LoadConfig, target: Target, files: Vec<FileInfo>, replay: Option<Vec<ReplayCall>>, rows: mpsc::Sender<RunRow>, log: Arc<LogBuffer>) -> Result<Run, String> {
    if cfg.concurrency == 0 {
        return Err("Concurrent calls must be at least 1.".into());
    }
    let n = replay.as_ref().map(|r| r.len() as u64).unwrap_or(cfg.total);
    if n == 0 {
        return Err("Total calls must be at least 1.".into());
    }
    if (cfg.concurrency as u64) > n {
        return Err("Concurrent calls cannot exceed total calls (1 ≤ C ≤ N).".into());
    }
    let seed = cfg.files.as_ref().map(|f| f.seed.unwrap_or_else(rand::random::<u64>));
    let plan = match (&cfg.files, &replay) {
        (Some(f), None) => {
            if files.is_empty() {
                return Err("No files were provided for a file-based run.".into());
            }
            if !f.repeat && (files.len() as u64) < n * f.per_call as u64 {
                return Err(format!("Found {} files but this run needs {}. Choose to repeat files or reduce the total calls.", files.len(), n * f.per_call as u64));
            }
            Some(FilePlan::new(files, f.per_call, seed.unwrap()))
        }
        _ => None,
    };
    let c = cfg.concurrency as usize;
    let client = http::build_client(c, cfg.insecure)?;
    let stats = Arc::new(Stats::new(n));
    let cancel = CancellationToken::new();
    let (ptx, prx) = watch::channel(false);
    let ctx = Arc::new(Ctx {
        limiter: cfg.max_rps.filter(|r| *r > 0.0).map(|r| Limiter { interval: Duration::from_secs_f64(1.0 / r), next: tokio::sync::Mutex::new(Instant::now()) }),
        cfg,
        n,
        target,
        client,
        next: AtomicU64::new(0),
        stats: stats.clone(),
        log: log.clone(),
        plan,
        replay,
        cancel: cancel.clone(),
        pause: prx,
        rows,
        reason: Mutex::new(None),
    });
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fin = finished.clone();
    let join = tokio::spawn(async move {
        let ticker = {
            let s = ctx.stats.clone();
            tokio::spawn(async move {
                let mut iv = tokio::time::interval(Duration::from_secs(1));
                iv.tick().await;
                loop {
                    iv.tick().await;
                    s.tick();
                }
            })
        };
        let mut handles = Vec::with_capacity(c);
        for i in 0..c {
            handles.push(tokio::spawn(worker(ctx.clone(), i)));
        }
        for h in handles {
            let _ = h.await;
        }
        ticker.abort();
        ctx.stats.tick();
        ctx.log.flush();
        let reason = ctx.reason.lock().unwrap().clone();
        let snap = ctx.stats.snapshot();
        let state = if reason.is_some() {
            "error_rate"
        } else if snap.completed >= ctx.n {
            "completed"
        } else {
            "stopped"
        };
        fin.store(true, SeqCst);
        RunResult { state: state.into(), reason, seed, summary: snap }
    });
    Ok(Run { stats, log, seed, pause: ptx, cancel, join: Mutex::new(Some(join)), finished })
}

async fn sleep_or_cancel(d: Duration, c: &CancellationToken) -> bool {
    tokio::select! { _ = tokio::time::sleep(d) => true, _ = c.cancelled() => false }
}

async fn worker(ctx: Arc<Ctx>, id: usize) {
    if ctx.cfg.ramp_up_ms > 0 {
        let d = Duration::from_millis(ctx.cfg.ramp_up_ms * id as u64 / ctx.cfg.concurrency as u64);
        if !sleep_or_cancel(d, &ctx.cancel).await {
            return;
        }
    }
    let mut pause = ctx.pause.clone();
    loop {
        while *pause.borrow() && !ctx.cancel.is_cancelled() {
            tokio::select! { _ = pause.changed() => {}, _ = ctx.cancel.cancelled() => {} }
        }
        if ctx.cancel.is_cancelled() {
            return;
        }
        if let Some(l) = &ctx.limiter {
            tokio::select! { _ = l.acquire() => {}, _ = ctx.cancel.cancelled() => return }
        }
        let idx = ctx.next.fetch_add(1, SeqCst);
        if idx >= ctx.n {
            return;
        }
        ctx.stats.started.fetch_add(1, SeqCst);
        run_call(&ctx, idx).await;
        if ctx.cfg.delay_ms > 0 && !sleep_or_cancel(Duration::from_millis(ctx.cfg.delay_ms), &ctx.cancel).await {
            return;
        }
    }
}

fn log_line(ctx: &Ctx, call: u64, event: &str, f: impl FnOnce(&mut LogLine)) {
    let mut l = LogLine { ts_ms: now_ms(), call_no: Some(call), event: event.into(), ..Default::default() };
    f(&mut l);
    ctx.log.push(l);
}

pub fn apply_auth(r: &mut Resolved, auth: &ActiveAuth, token: Option<&str>) {
    match auth {
        ActiveAuth::None => {}
        ActiveAuth::Static { header, value } => r.set_header(header, value),
        ActiveAuth::Dynamic(tm) => {
            if let Some(t) = token {
                let (h, p) = tm.header();
                r.set_header(&h, &format!("{p}{t}"));
            }
        }
    }
}

async fn run_call(ctx: &Arc<Ctx>, idx: u64) {
    // ---- plan the call: number and files
    let (call_no, files): (u64, Vec<(PathBuf, u64)>) = match (&ctx.replay, &ctx.plan) {
        (Some(r), _) => {
            let c = &r[idx as usize];
            (c.call_no, c.files.iter().map(|p| (PathBuf::from(p), std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))).collect())
        }
        (None, Some(p)) => (idx + 1, p.files_for_call(idx).into_iter().map(|f| (f.path, f.size)).collect()),
        _ => (idx + 1, vec![]),
    };
    let file_paths: Vec<String> = files.iter().map(|(p, _)| p.display().to_string()).collect();
    let file_names: Vec<String> = files.iter().map(|(p, _)| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    for n in &file_names {
        log_line(ctx, call_no, "file", |l| l.file = Some(n.clone()));
    }
    let mut req = ctx.target.base.clone();
    if !files.is_empty() {
        let field = ctx.cfg.files.as_ref().map(|f| f.field_name.clone()).unwrap_or_else(|| "file".into());
        let paths: Vec<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
        match &mut req.body {
            RBody::Multipart(parts) => parts.push(RPart { name: field, text: None, files: paths, content_type: None }),
            RBody::File(p) => *p = paths[0].clone(),
            _ => req.body = RBody::Multipart(vec![RPart { name: field, text: None, files: paths, content_type: None }]),
        }
    }
    let file_size: u64 = files.iter().map(|(_, s)| *s).sum();
    let nfiles = files.len() as u64;
    let start_ms = now_ms();
    let t0 = Instant::now();

    // ---- authentication
    let mut token = None;
    if let ActiveAuth::Dynamic(tm) = &ctx.target.auth {
        match tm.ensure().await {
            Ok(t) => token = Some(t),
            Err(e) => {
                finish(ctx, call_no, &req, nfiles, file_size, start_ms, t0, &file_names, &file_paths, Err(SendError::Network(format!("login failed: {e}"))), false, 0).await;
                return;
            }
        }
    }
    apply_auth(&mut req, &ctx.target.auth, token.as_deref());

    let opts = SendOptions { timeout: ctx.cfg.timeout_ms.map(Duration::from_millis), body_cap: ctx.cfg.body_cap, cancel: Some(ctx.cancel.clone()), ..Default::default() };
    ctx.stats.call_started();
    log_line(ctx, call_no, "start", |l| l.message = Some(volley_core::secrets::mask(&format!("{} {}", req.method, req.url), &ctx.target.mask)));
    let mut res = http::send(&ctx.client, &req, &opts).await;
    let mut retried = false;
    if let (Ok(r), ActiveAuth::Dynamic(tm), Some(used)) = (&res, &ctx.target.auth, token.clone()) {
        if r.status == 401 {
            log_line(ctx, call_no, "retry", |l| {
                l.status = Some(401);
                l.message = Some("401 received: refreshing token once, then retrying this call".into())
            });
            match tm.renew(&used).await {
                Ok(nt) => {
                    apply_auth(&mut req, &ctx.target.auth, Some(&nt));
                    retried = true;
                    res = http::send(&ctx.client, &req, &opts).await;
                }
                Err(e) => res = Err(SendError::Network(format!("token refresh failed: {e}"))),
            }
        }
    }
    ctx.stats.call_ended();
    if matches!(res, Err(SendError::Cancelled)) {
        return; // not counted: stopped by the user
    }
    finish(ctx, call_no, &req, nfiles, file_size, start_ms, t0, &file_names, &file_paths, res, retried, if retried { 1 } else { 0 }).await;
}

#[allow(clippy::too_many_arguments)]
async fn finish(ctx: &Arc<Ctx>, call_no: u64, req: &Resolved, nfiles: u64, file_size: u64, start_ms: i64, t0: Instant, file_names: &[String], file_paths: &[String], res: Result<http::HttpResponse, SendError>, retried: bool, retries: i64) {
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let cap = ctx.cfg.body_cap;
    let mask = |s: &str| volley_core::secrets::mask(s, &ctx.target.mask);
    let mut info = http::describe(req);
    info.url = mask(&info.url);
    info.body = mask(&info.body);
    let (kind, status, bytes, error, snippet, headers): (Kind, Option<u16>, u64, Option<String>, String, Vec<(String, String)>) = match &res {
        Ok(r) => {
            let sn: String = String::from_utf8_lossy(&r.body[..r.body.len().min(cap)]).into_owned();
            (if r.status >= 400 { Kind::HttpError } else { Kind::Ok }, Some(r.status), r.size, if r.status >= 400 { Some(format!("HTTP {}", r.status)) } else { None }, mask(&sn), r.headers.clone())
        }
        Err(SendError::File { path, message }) => (Kind::File, None, 0, Some(mask(&format!("file error: {path}: {message}"))), String::new(), vec![]),
        Err(SendError::Timeout) => (Kind::Timeout, None, 0, Some("timeout".into()), String::new(), vec![]),
        Err(e) => (Kind::Network, None, 0, Some(mask(&e.to_string())), String::new(), vec![]),
    };
    let duration = res.as_ref().map(|r| r.duration_ms).unwrap_or(total_ms).max(if retried { total_ms } else { 0.0 });
    let (failed, completed) = ctx.stats.record(&Outcome { kind, status, duration_ms: duration, resp_bytes: bytes, retried, files: nfiles });
    let short_err = error.as_ref().map(|e| e.chars().take(120).collect::<String>());
    log_line(ctx, call_no, if kind == Kind::Ok || kind == Kind::HttpError { "response" } else { "error" }, |l| {
        l.file = file_names.first().cloned().map(|f| if file_names.len() > 1 { format!("{f} (+{})", file_names.len() - 1) } else { f });
        l.status = status;
        l.duration_ms = Some(duration);
        l.message = short_err.clone();
        l.detail = Some(Box::new(LogDetail { request: Some(info), response_headers: headers.clone(), snippet: snippet.chars().take(2000).collect() }));
    });
    let hdr_json = (kind != Kind::Ok).then(|| serde_json::to_string(&headers).unwrap_or_default().chars().take(2048).collect::<String>());
    let row = RunRow {
        call_no: call_no as i64,
        start_ms,
        files: file_paths.to_vec(),
        file_size: file_size as i64,
        method: req.method.clone(),
        url: mask(&req.url),
        status: status.map(|s| s as i64),
        duration_ms: duration,
        resp_bytes: bytes as i64,
        retries,
        error,
        kind: kind.as_str().into(),
        snippet,
        headers: hdr_json,
    };
    let _ = ctx.rows.send(row).await;
    if let Some(limit) = ctx.cfg.stop_error_rate {
        if completed >= ctx.cfg.min_calls_for_error_rate && (failed as f64 * 100.0 / completed as f64) > limit && !ctx.cancel.is_cancelled() {
            *ctx.reason.lock().unwrap() = Some(format!("Stopped: error rate {:.1}% exceeded the {limit}% limit after {completed} calls.", failed as f64 * 100.0 / completed as f64));
            ctx.cancel.cancel();
        }
    }
}

/// Batches rows into SQLite (every 500 rows or 250 ms). Returns rows written.
pub fn spawn_row_writer(db_path: PathBuf, run_id: String, mut rx: mpsc::Receiver<RunRow>) -> tokio::task::JoinHandle<Result<u64, String>> {
    tokio::spawn(async move {
        let conn = rusqlite_open(&db_path)?;
        let conn = Arc::new(Mutex::new(conn));
        let mut buf: Vec<RunRow> = Vec::new();
        let mut written = 0u64;
        let mut iv = tokio::time::interval(Duration::from_millis(250));
        let flush = |buf: Vec<RunRow>, conn: Arc<Mutex<volley_storage_conn::Conn>>, run_id: String| async move {
            tokio::task::spawn_blocking(move || volley_storage::runs::insert_rows(&mut conn.lock().unwrap(), &run_id, &buf).map(|_| buf.len() as u64).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())?
        };
        loop {
            tokio::select! {
                r = rx.recv() => match r {
                    Some(row) => { buf.push(row); if buf.len() >= 500 { written += flush(std::mem::take(&mut buf), conn.clone(), run_id.clone()).await?; } }
                    None => break,
                },
                _ = iv.tick() => if !buf.is_empty() { written += flush(std::mem::take(&mut buf), conn.clone(), run_id.clone()).await?; }
            }
        }
        if !buf.is_empty() {
            written += flush(buf, conn, run_id).await?;
        }
        Ok(written)
    })
}

mod volley_storage_conn {
    pub use volley_storage::db::Conn;
}
fn rusqlite_open(p: &std::path::Path) -> Result<volley_storage::db::Conn, String> {
    volley_storage::Db::open(p).map(|d| d.conn).map_err(|e| e.to_string())
}
