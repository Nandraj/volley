use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use volley_core::auth::TokenManager;
use volley_core::http::{RBody, Resolved};
use volley_core::vars::VarScope;
use volley_core::*;
use volley_load::files::{self, ScanOpts};
use volley_load::log::LogBuffer;
use volley_load::*;
use volley_storage::runs::{self, RowQuery, RunRow};
use volley_testserver::{spawn, Server};

async fn server() -> Server {
    spawn(([127, 0, 0, 1], 0).into(), 3600).await
}
fn get(url: String) -> Target {
    Target { base: Resolved { method: "GET".into(), url, headers: vec![], body: RBody::None, missing_vars: vec![] }, auth: ActiveAuth::None, mask: vec![] }
}
fn cfg(total: u64, c: u32) -> LoadConfig {
    serde_json::from_value(serde_json::json!({"total": total, "concurrency": c})).unwrap()
}

struct Done {
    result: RunResult,
    rows: Vec<RunRow>,
    db: volley_storage::Db,
    run_id: String,
    _dir: tempfile::TempDir,
}

async fn run_with(cfg: LoadConfig, target: Target, files_found: Vec<files::FileInfo>, replay: Option<Vec<ReplayCall>>, hook: impl FnOnce(&Run)) -> Done {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let db = volley_storage::Db::open(&path).unwrap();
    let run_id = "run1".to_string();
    runs::create_run(&db.conn, &run_id, "t", 0, &serde_json::json!({})).unwrap();
    let (tx, rx) = mpsc::channel(1000);
    let writer = spawn_row_writer(path.clone(), run_id.clone(), rx);
    let log = Arc::new(LogBuffer::new(Some(&dir.path().join("log.jsonl")), 1000));
    let run = start(cfg, target, files_found, replay, tx, log).unwrap();
    hook(&run);
    let result = run.wait().await.unwrap();
    drop(run);
    let written = writer.await.unwrap().unwrap();
    let (rows, total) = runs::rows_page(&db.conn, &run_id, &RowQuery { limit: 5000, ..Default::default() }).unwrap();
    assert_eq!(written as i64, total);
    Done { result, rows, db, run_id, _dir: dir }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn exactly_n_calls_and_never_more_than_c_in_flight() {
    let s = server().await;
    let d = run_with(cfg(200, 20), get(s.url("/slow?ms=25")), vec![], None, |_| {}).await;
    let snap = &d.result.summary;
    assert_eq!(snap.completed, 200);
    assert_eq!(d.rows.len(), 200);
    assert_eq!(d.result.state, "completed");
    assert!(snap.peak_in_flight <= 20, "client peak {}", snap.peak_in_flight);
    assert!(snap.peak_in_flight >= 15, "should actually use the concurrency, got {}", snap.peak_in_flight);
    let st = &s.state.stats;
    assert_eq!(st.total.load(std::sync::atomic::Ordering::SeqCst), 200, "server saw exactly N requests");
    assert!(st.peak_in_flight.load(std::sync::atomic::Ordering::SeqCst) <= 20, "server-side peak");
    // call numbers are exactly 1..=N, each once
    let nos: HashSet<i64> = d.rows.iter().map(|r| r.call_no).collect();
    assert_eq!(nos, (1..=200).collect());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rejects_invalid_c_and_n() {
    let s = server().await;
    let (tx, _rx) = mpsc::channel(10);
    let l = Arc::new(LogBuffer::new(None, 10));
    assert!(start(cfg(5, 6), get(s.url("/echo")), vec![], None, tx.clone(), l.clone()).is_err());
    assert!(start(cfg(5, 0), get(s.url("/echo")), vec![], None, tx.clone(), l.clone()).is_err());
    assert!(start(cfg(0, 1), get(s.url("/echo")), vec![], None, tx, l).is_err());
}

fn make_files(n: usize) -> (tempfile::TempDir, Vec<files::FileInfo>) {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("sub")).unwrap();
    for i in 0..n {
        let p = if i % 2 == 0 { d.path().join(format!("f{i}.txt")) } else { d.path().join("sub").join(format!("f{i}.txt")) };
        std::fs::write(p, format!("content {i}")).unwrap();
    }
    std::fs::write(d.path().join("ignore.bin"), "x").unwrap();
    let f = files::scan(&ScanOpts { dir: d.path().display().to_string(), recursive: true, extensions: vec!["txt".into()] }).unwrap();
    (d, f)
}
fn upload_target(url: String) -> Target {
    let mut t = get(url);
    t.base.method = "POST".into();
    t.base.body = RBody::Multipart(vec![http::RPart { name: "label".into(), text: Some("x".into()), files: vec![], content_type: None }]);
    t
}
fn fcfg(total: u64, c: u32, per: usize, seed: u64, repeat: bool) -> LoadConfig {
    serde_json::from_value(serde_json::json!({"total": total, "concurrency": c, "files": {"dir": "x", "recursive": true, "perCall": per, "fieldName": "upload", "seed": seed, "repeat": repeat}})).unwrap()
}
use volley_core::http;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn file_runs_never_repeat_and_are_reproducible() {
    let s = server().await;
    let (_d, found) = make_files(120);
    assert_eq!(found.len(), 120); // extension filter + subfolders
    let a = run_with(fcfg(50, 10, 2, 7, false), upload_target(s.url("/upload")), found.clone(), None, |_| {}).await;
    assert_eq!(a.result.summary.completed, 50);
    assert_eq!(a.result.summary.c2xx, 50);
    assert_eq!(a.result.summary.files_processed, 100);
    let all: Vec<String> = a.rows.iter().flat_map(|r| r.files.clone()).collect();
    let uniq: HashSet<_> = all.iter().cloned().collect();
    assert_eq!(all.len(), 100);
    assert_eq!(uniq.len(), 100, "a file was used twice");
    let server_names = s.state.stats.upload_names.lock().unwrap().clone();
    assert_eq!(server_names.iter().collect::<HashSet<_>>().len(), 100);
    assert_eq!(server_names.len(), 100);
    // same seed => same call->files mapping
    let b = run_with(fcfg(50, 10, 2, 7, false), upload_target(s.url("/upload")), found.clone(), None, |_| {}).await;
    let map = |d: &Done| d.rows.iter().map(|r| (r.call_no, r.files.clone())).collect::<HashMap<_, _>>();
    assert_eq!(map(&a), map(&b));
    let c = run_with(fcfg(50, 10, 2, 8, false), upload_target(s.url("/upload")), found, None, |_| {}).await;
    assert_ne!(map(&a), map(&c));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shortage_is_refused_unless_repeat_is_chosen() {
    let s = server().await;
    let (_d, found) = make_files(10);
    let (tx, _rx) = mpsc::channel(10);
    let l = Arc::new(LogBuffer::new(None, 10));
    let err = start(fcfg(20, 4, 1, 1, false), upload_target(s.url("/upload")), found.clone(), None, tx, l);
    assert!(err.is_err());
    let sh = files::shortage(10, 20, 1).unwrap();
    assert_eq!((sh.found, sh.needed, sh.max_calls), (10, 20, 10));
    // option "reduce": caller lowers N to floor(F / per_call)
    let d = run_with(fcfg(sh.max_calls, 4, 1, 1, false), upload_target(s.url("/upload")), found.clone(), None, |_| {}).await;
    assert_eq!(d.result.summary.completed, 10);
    // option "repeat"
    let d = run_with(fcfg(25, 4, 1, 1, true), upload_target(s.url("/upload")), found, None, |_| {}).await;
    assert_eq!(d.result.summary.completed, 25);
    let used: Vec<_> = d.rows.iter().flat_map(|r| r.files.clone()).collect();
    assert_eq!(used.len(), 25);
    // within the first full pass (10 calls) nothing repeats
    let mut first: Vec<_> = d.rows.iter().filter(|r| r.call_no <= 10).flat_map(|r| r.files.clone()).collect();
    first.sort();
    first.dedup();
    assert_eq!(first.len(), 10);
}

#[test]
fn scan_errors_are_clear() {
    let o = |d: &str| ScanOpts { dir: d.into(), recursive: false, extensions: vec![] };
    assert_eq!(files::scan(&o("")), Err(files::ScanError::NoPath));
    assert!(matches!(files::scan(&o("/definitely/not/here")), Err(files::ScanError::Missing(_))));
    let d = tempfile::tempdir().unwrap();
    assert!(matches!(files::scan(&o(&d.path().display().to_string())), Err(files::ScanError::Empty(_))));
    let f = d.path().join("a.txt");
    std::fs::write(&f, "x").unwrap();
    assert!(matches!(files::scan(&o(&f.display().to_string())), Err(files::ScanError::NotADirectory(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn counters_match_rows_for_http_errors() {
    let s = server().await;
    let d = run_with(cfg(60, 6), get(s.url("/status/400")), vec![], None, |_| {}).await;
    let snap = &d.result.summary;
    assert_eq!((snap.c4xx, snap.failed, snap.succeeded, snap.completed), (60, 60, 0, 60));
    assert_eq!(snap.codes.get(&400), Some(&60));
    let (rows, total) = runs::rows_page(&d.db.conn, &d.run_id, &RowQuery { filter: Some("4xx".into()), ..Default::default() }).unwrap();
    assert_eq!((rows.len(), total), (60, 60));
    let d5 = run_with(cfg(30, 3), get(s.url("/status/500")), vec![], None, |_| {}).await;
    assert_eq!((d5.result.summary.c5xx, d5.rows.len()), (30, 30));
    assert!(d5.rows.iter().all(|r| r.status == Some(500) && r.kind == "http_error"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn network_errors_timeouts_and_file_errors_are_separate() {
    let s = server().await;
    // closed port
    let d = run_with(cfg(10, 2), get("http://127.0.0.1:1/x".into()), vec![], None, |_| {}).await;
    assert_eq!((d.result.summary.network_errors, d.result.summary.timeouts, d.result.summary.c2xx), (10, 0, 0));
    // timeout
    let mut c = cfg(6, 3);
    c.timeout_ms = Some(100);
    let d = run_with(c, get(s.url("/slow?ms=1500")), vec![], None, |_| {}).await;
    assert_eq!((d.result.summary.timeouts, d.result.summary.network_errors), (6, 0));
    // file error: file disappears before the call
    let (dir, found) = make_files(6);
    for f in found.iter().take(2) {
        std::fs::remove_file(&f.path).unwrap();
    }
    let d = run_with(fcfg(6, 2, 1, 3, false), upload_target(s.url("/upload")), found, None, |_| {}).await;
    let snap = &d.result.summary;
    eprintln!("{:?}", d.rows.iter().map(|r| (r.call_no, r.kind.clone(), r.error.clone())).collect::<Vec<_>>());
    assert_eq!(snap.file_errors, 2, "file errors counted apart from HTTP failures");
    assert_eq!(snap.c2xx, 4);
    assert_eq!(snap.c4xx + snap.c5xx, 0);
    assert_eq!((snap.files_succeeded, snap.files_failed), (4, 2));
    let (rows, _) = runs::rows_page(&d.db.conn, &d.run_id, &RowQuery { filter: Some("errors".into()), ..Default::default() }).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.kind == "file" && r.status.is_none()));
    drop(dir);
}

fn token_cfg(base: &str, with_refresh: bool) -> TokenEndpoint {
    TokenEndpoint {
        url: format!("{base}/login"), method: "POST".into(), headers: vec![], encoding: "json".into(),
        fields: vec![AuthField { key: "username".into(), value: "user".into(), secret: false, secret_ref: None }, AuthField { key: "password".into(), value: "pass".into(), secret: true, secret_ref: None }],
        token_path: "$.access_token".into(), expiry_path: None, refresh_token_path: with_refresh.then(|| "$.refresh_token".into()), refresh_field: "refresh_token".into(),
        header: "Authorization".into(), prefix: "Bearer ".into(),
    }
}

async fn expiry_run(with_refresh: bool) -> (Done, Arc<TokenManager>, Server) {
    let s = server().await;
    let client = http::build_client(10, false).unwrap();
    let tm = Arc::new(TokenManager::new(token_cfg(&format!("http://{}", s.addr), with_refresh), VarScope::new(), client));
    let r = tm.login().await;
    assert!(r.ok, "{:?}", r);
    let mut t = get(s.url("/protected"));
    t.auth = ActiveAuth::Dynamic(tm.clone());
    let mut c = cfg(300, 30);
    c.delay_ms = 20;
    let url = s.url("/expire");
    let d = run_with(c, t, vec![], None, move |_| {
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            reqwest::Client::new().post(url).send().await.unwrap();
        });
    })
    .await;
    (d, tm, s)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn token_refreshes_exactly_once_under_concurrency() {
    let (d, tm, s) = expiry_run(true).await;
    let snap = &d.result.summary;
    assert_eq!(snap.completed, 300);
    assert_eq!(snap.c2xx, 300, "every call succeeded after the retry: {:?}", snap.codes);
    assert_eq!(tm.refresh_count(), 1, "client refreshed once for all workers");
    assert_eq!(s.state.stats.refreshes.load(std::sync::atomic::Ordering::SeqCst), 1, "server saw one refresh");
    assert_eq!(s.state.stats.logins.load(std::sync::atomic::Ordering::SeqCst), 1, "only the initial login");
    assert!(snap.auth_retries >= 1, "retries counted separately");
    assert_eq!(snap.auth_retries, s.state.stats.unauthorized.load(std::sync::atomic::Ordering::SeqCst), "each 401 was retried exactly once");
    assert_eq!(d.rows.iter().filter(|r| r.retries == 1).count() as u64, snap.auth_retries);
    assert!(snap.c4xx == 0, "the 401s are not counted as final results");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn token_relogin_once_when_no_refresh_token() {
    let (d, tm, s) = expiry_run(false).await;
    assert_eq!(d.result.summary.c2xx, 300);
    assert_eq!(tm.refresh_count(), 1);
    assert_eq!(s.state.stats.logins.load(std::sync::atomic::Ordering::SeqCst), 2, "initial login + one re-login");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_login_is_reported_with_status_and_body() {
    let s = server().await;
    let mut cfgt = token_cfg(&format!("http://{}", s.addr), false);
    cfgt.fields[1].value = "wrong".into();
    let tm = TokenManager::new(cfgt, VarScope::new(), http::build_client(2, false).unwrap());
    let r = tm.login().await;
    assert!(!r.ok);
    assert_eq!(r.status, Some(401));
    assert!(r.body.contains("invalid credentials"));
    assert!(tm.current().is_none());
    // wrong token path
    let mut c2 = token_cfg(&format!("http://{}", s.addr), false);
    c2.token_path = "$.nope".into();
    let r2 = TokenManager::new(c2, VarScope::new(), http::build_client(2, false).unwrap()).login().await;
    assert!(!r2.ok && r2.error.unwrap().contains("not found"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_cancels_in_flight_and_keeps_partial_results() {
    let _s = server().await;
    let d = {
        let s2 = server().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = volley_storage::Db::open(&path).unwrap();
        runs::create_run(&db.conn, "r", "t", 0, &serde_json::json!({})).unwrap();
        let (tx, rx) = mpsc::channel(100);
        let w = spawn_row_writer(path, "r".into(), rx);
        let run = start(cfg(500, 10), get(s2.url("/slow?ms=300")), vec![], None, tx, Arc::new(LogBuffer::new(None, 100))).unwrap();
        tokio::time::sleep(Duration::from_millis(700)).await;
        run.stop();
        let res = run.wait().await.unwrap();
        w.await.unwrap().unwrap();
        let n = runs::count_rows(&db.conn, "r").unwrap();
        (res, n)
    };
    assert_eq!(d.0.state, "stopped");
    assert!(d.0.summary.completed > 0 && d.0.summary.completed < 500, "{}", d.0.summary.completed);
    assert_eq!(d.0.summary.completed as i64, d.1, "rows == counted completions");
    assert_eq!(d.0.summary.in_flight, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_holds_new_calls_until_resume() {
    let s = server().await;
    let (tx, rx) = mpsc::channel(1000);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let db = volley_storage::Db::open(&path).unwrap();
    runs::create_run(&db.conn, "r", "t", 0, &serde_json::json!({})).unwrap();
    let w = spawn_row_writer(path, "r".into(), rx);
    let run = start(cfg(100, 5), get(s.url("/slow?ms=30")), vec![], None, tx, Arc::new(LogBuffer::new(None, 100))).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    run.pause();
    tokio::time::sleep(Duration::from_millis(150)).await; // let in-flight finish
    let c1 = run.stats.snapshot().completed;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let c2 = run.stats.snapshot().completed;
    assert_eq!(c1, c2, "no new calls while paused");
    assert!(c1 < 100);
    run.resume();
    let res = run.wait().await.unwrap();
    w.await.unwrap().unwrap();
    assert_eq!(res.summary.completed, 100);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn max_rps_and_ramp_up_and_error_rate_stop() {
    let s = server().await;
    let mut c = cfg(20, 5);
    c.max_rps = Some(20.0);
    let t = Instant::now();
    let d = run_with(c, get(s.url("/echo")), vec![], None, |_| {}).await;
    assert_eq!(d.result.summary.completed, 20);
    assert!(t.elapsed() >= Duration::from_millis(850), "rate limit not applied: {:?}", t.elapsed());
    let mut c = cfg(400, 4);
    c.stop_error_rate = Some(50.0);
    c.min_calls_for_error_rate = 10;
    let d = run_with(c, get(s.url("/status/500")), vec![], None, |_| {}).await;
    assert_eq!(d.result.state, "error_rate");
    assert!(d.result.reason.unwrap().contains("error rate"));
    assert!(d.result.summary.completed < 400);
    let mut c = cfg(8, 4);
    c.ramp_up_ms = 400;
    let t = Instant::now();
    run_with(c, get(s.url("/slow?ms=10")), vec![], None, |_| {}).await;
    assert!(t.elapsed() >= Duration::from_millis(250));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retry_failed_only_replays_exact_calls() {
    let s = server().await;
    let (_d, found) = make_files(8);
    std::fs::remove_file(&found[0].path).unwrap();
    std::fs::remove_file(&found[3].path).unwrap();
    let first = run_with(fcfg(8, 2, 1, 5, false), upload_target(s.url("/upload")), found.clone(), None, |_| {}).await;
    let failed = runs::failed_rows(&first.db.conn, &first.run_id).unwrap();
    assert_eq!(failed.len(), 2);
    // restore the files then replay only the failed calls
    std::fs::write(&found[0].path, "a").unwrap();
    std::fs::write(&found[3].path, "b").unwrap();
    let replay: Vec<ReplayCall> = failed.iter().map(|r| ReplayCall { call_no: r.call_no as u64, files: r.files.clone() }).collect();
    let second = run_with(fcfg(2, 2, 1, 5, false), upload_target(s.url("/upload")), vec![], Some(replay), |_| {}).await;
    assert_eq!(second.result.summary.completed, 2);
    assert_eq!(second.result.summary.c2xx, 2);
    let nos: HashSet<i64> = second.rows.iter().map(|r| r.call_no).collect();
    let want: HashSet<i64> = failed.iter().map(|r| r.call_no).collect();
    assert_eq!(nos, want);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn exports_match_rows_and_escape_formulas() {
    let s = server().await;
    let d = run_with(cfg(30, 3), get(s.url("/status/400")), vec![], None, |_| {}).await;
    let mut buf = Vec::new();
    let n = export::export_csv(&d.db.conn, &d.run_id, &RowQuery::default(), &mut buf).unwrap();
    assert_eq!(n, 30);
    let text = String::from_utf8(buf).unwrap();
    assert_eq!(text.lines().count(), 31);
    // filtered export
    let mut buf = Vec::new();
    let n = export::export_csv(&d.db.conn, &d.run_id, &RowQuery { filter: Some("2xx".into()), ..Default::default() }, &mut buf).unwrap();
    assert_eq!(n, 0);
    // a hostile snippet is neutralised
    let mut row = d.rows[0].clone();
    row.call_no = 999;
    row.snippet = "=HYPERLINK(\"http://evil\")".into();
    row.error = Some("@cmd".into());
    let mut conn = volley_storage::Db::open(d._dir.path().join("t.db").as_path()).unwrap().conn;
    runs::insert_rows(&mut conn, &d.run_id, &[row]).unwrap();
    let mut buf = Vec::new();
    export::export_csv(&conn, &d.run_id, &RowQuery { search: Some("HYPERLINK".into()), ..Default::default() }, &mut buf).unwrap();
    let t = String::from_utf8(buf).unwrap();
    assert!(t.contains("\"'=HYPERLINK(\"\"http://evil\"\")\""), "{t}");
    assert!(t.contains(",'@cmd,"));
    // json carries settings + summary
    let meta = runs::get_run(&conn, &d.run_id).unwrap().unwrap();
    let mut jb = Vec::new();
    export::export_json(&conn, &meta, &RowQuery::default(), &mut jb).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&jb).unwrap();
    assert!(v["settings"].is_object() && v["rows"].as_array().unwrap().len() == 31);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "heavy: 100,000 calls at 500 concurrency; run with --release -- --ignored"]
async fn hundred_thousand_calls_at_500_concurrency() {
    volley_load::system::raise_open_files(65536);
    let s = server().await;
    let t = Instant::now();
    let d = run_with(cfg(100_000, 500), get(s.url("/echo")), vec![], None, |_| {}).await;
    eprintln!("100k calls in {:?}: {:.0} rps, peak {}", t.elapsed(), 100_000.0 / t.elapsed().as_secs_f64(), d.result.summary.peak_in_flight);
    let sm = &d.result.summary;
    eprintln!("2xx {} network {} timeouts {} peak {}", sm.c2xx, sm.network_errors, sm.timeouts, sm.peak_in_flight);
    assert_eq!(sm.completed, 100_000);
    assert_eq!(sm.c2xx + sm.network_errors + sm.timeouts, 100_000, "every call is accounted for exactly once");
    assert_eq!(d.rows.len(), 5000); // first page only
    assert!(d.result.summary.peak_in_flight <= 500);
    let n = runs::count_rows(&d.db.conn, &d.run_id).unwrap();
    assert_eq!(n, 100_000);
    // a few connection resets under extreme load can still reach the server
    let seen = s.state.stats.total.load(std::sync::atomic::Ordering::SeqCst);
    assert!(seen >= sm.c2xx && seen <= 100_000, "server saw {seen}");
}
