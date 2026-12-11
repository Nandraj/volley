use hdrhistogram::Histogram;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Ok,
    HttpError,
    Network,
    Timeout,
    File,
}
impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Ok => "ok",
            Kind::HttpError => "http_error",
            Kind::Network => "network",
            Kind::Timeout => "timeout",
            Kind::File => "file",
        }
    }
}

pub struct Outcome {
    pub kind: Kind,
    pub status: Option<u16>,
    pub duration_ms: f64,
    pub resp_bytes: u64,
    pub retried: bool,
    pub files: u64,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SeriesPoint {
    pub t: f64,
    pub rps: f64,
    pub avg_ms: f64,
    pub p95_ms: f64,
    pub errors: u64,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Latency {
    pub min: f64,
    pub avg: f64,
    pub p50: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub total: u64,
    pub queued: u64,
    pub in_flight: u64,
    pub peak_in_flight: u64,
    pub completed: u64,
    pub remaining: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub files_processed: u64,
    pub files_succeeded: u64,
    pub files_failed: u64,
    pub c2xx: u64,
    pub c3xx: u64,
    pub c4xx: u64,
    pub c5xx: u64,
    pub codes: BTreeMap<u16, u64>,
    pub network_errors: u64,
    pub timeouts: u64,
    pub file_errors: u64,
    /// Calls retried after a 401 token refresh (counted separately from `completed`).
    pub auth_retries: u64,
    pub bytes: u64,
    pub rps_now: f64,
    pub rps_avg: f64,
    pub elapsed_secs: f64,
    pub eta_secs: Option<f64>,
    pub latency: Latency,
    pub series: Vec<SeriesPoint>,
}

struct Inner {
    hist: Histogram<u64>,
    win: Histogram<u64>,
    codes: BTreeMap<u16, u64>,
    c: [u64; 4],
    network: u64,
    timeouts: u64,
    file_errors: u64,
    auth_retries: u64,
    completed: u64,
    succeeded: u64,
    failed: u64,
    files_p: u64,
    files_ok: u64,
    files_bad: u64,
    bytes: u64,
    series: Vec<SeriesPoint>,
    win_completed: u64,
    win_errors: u64,
    last_tick: Instant,
    paused_total: Duration,
    paused_at: Option<Instant>,
}

pub struct Stats {
    total: u64,
    start: Instant,
    pub started: AtomicU64,
    pub in_flight: AtomicU64,
    pub peak: AtomicU64,
    inner: Mutex<Inner>,
}

fn hist() -> Histogram<u64> {
    Histogram::new_with_bounds(1, 3_600_000_000, 3).unwrap()
}

impl Stats {
    pub fn new(total: u64) -> Self {
        let now = Instant::now();
        Stats {
            total,
            start: now,
            started: 0.into(),
            in_flight: 0.into(),
            peak: 0.into(),
            inner: Mutex::new(Inner {
                hist: hist(), win: hist(), codes: BTreeMap::new(), c: [0; 4], network: 0, timeouts: 0, file_errors: 0, auth_retries: 0, completed: 0, succeeded: 0, failed: 0,
                files_p: 0, files_ok: 0, files_bad: 0, bytes: 0, series: vec![], win_completed: 0, win_errors: 0, last_tick: now, paused_total: Duration::ZERO, paused_at: None,
            }),
        }
    }

    pub fn call_started(&self) -> u64 {
        let n = self.in_flight.fetch_add(1, SeqCst) + 1;
        self.peak.fetch_max(n, SeqCst);
        n
    }
    pub fn call_ended(&self) {
        self.in_flight.fetch_sub(1, SeqCst);
    }

    pub fn set_paused(&self, p: bool) {
        let mut i = self.inner.lock().unwrap();
        match (p, i.paused_at) {
            (true, None) => i.paused_at = Some(Instant::now()),
            (false, Some(t)) => {
                i.paused_total += t.elapsed();
                i.paused_at = None;
            }
            _ => {}
        }
    }

    fn elapsed(&self, i: &Inner) -> f64 {
        let paused = i.paused_total + i.paused_at.map_or(Duration::ZERO, |t| t.elapsed());
        self.start.elapsed().saturating_sub(paused).as_secs_f64()
    }

    /// Returns the number of failed calls and completed calls so far (for the error-rate stop).
    pub fn record(&self, o: &Outcome) -> (u64, u64) {
        let mut i = self.inner.lock().unwrap();
        i.completed += 1;
        i.win_completed += 1;
        i.bytes += o.resp_bytes;
        i.files_p += o.files;
        if o.retried {
            i.auth_retries += 1;
        }
        if let Some(s) = o.status {
            *i.codes.entry(s).or_default() += 1;
            let idx = (s / 100).saturating_sub(2) as usize;
            if idx < 4 {
                i.c[idx] += 1;
            }
            let us = (o.duration_ms * 1000.0).max(1.0) as u64;
            let _ = i.hist.record(us);
            let _ = i.win.record(us);
        }
        match o.kind {
            Kind::Ok => {
                i.succeeded += 1;
                i.files_ok += o.files;
            }
            k => {
                i.failed += 1;
                i.win_errors += 1;
                i.files_bad += o.files;
                match k {
                    Kind::Network => i.network += 1,
                    Kind::Timeout => i.timeouts += 1,
                    Kind::File => i.file_errors += 1,
                    _ => {}
                }
            }
        }
        (i.failed, i.completed)
    }

    /// Called once per second: append a chart point.
    pub fn tick(&self) {
        let mut i = self.inner.lock().unwrap();
        let dt = i.last_tick.elapsed().as_secs_f64().max(0.001);
        let t = self.elapsed(&i);
        let p = SeriesPoint {
            t,
            rps: i.win_completed as f64 / dt,
            avg_ms: if i.win.len() > 0 { i.win.mean() / 1000.0 } else { 0.0 },
            p95_ms: if i.win.len() > 0 { i.win.value_at_quantile(0.95) as f64 / 1000.0 } else { 0.0 },
            errors: i.win_errors,
        };
        if i.paused_at.is_none() {
            i.series.push(p);
            if i.series.len() > 3600 {
                // keep memory bounded: halve resolution of the older half
                let keep: Vec<_> = i.series.iter().enumerate().filter(|(n, _)| n % 2 == 0 || *n > 1800).map(|(_, p)| p.clone()).collect();
                i.series = keep;
            }
        }
        i.win.reset();
        i.win_completed = 0;
        i.win_errors = 0;
        i.last_tick = Instant::now();
    }

    pub fn snapshot(&self) -> Snapshot {
        let i = self.inner.lock().unwrap();
        let started = self.started.load(SeqCst).min(self.total);
        let el = self.elapsed(&i);
        let ms = |v: u64| v as f64 / 1000.0;
        let latency = if i.hist.len() > 0 {
            Latency { min: ms(i.hist.min()), avg: i.hist.mean() / 1000.0, p50: ms(i.hist.value_at_quantile(0.5)), p90: ms(i.hist.value_at_quantile(0.9)), p95: ms(i.hist.value_at_quantile(0.95)), p99: ms(i.hist.value_at_quantile(0.99)), max: ms(i.hist.max()) }
        } else {
            Latency::default()
        };
        let rps_avg = if el > 0.0 { i.completed as f64 / el } else { 0.0 };
        let remaining = self.total.saturating_sub(i.completed);
        let skip = i.series.len().saturating_sub(900);
        Snapshot {
            total: self.total,
            queued: self.total - started,
            in_flight: self.in_flight.load(SeqCst),
            peak_in_flight: self.peak.load(SeqCst),
            completed: i.completed,
            remaining,
            succeeded: i.succeeded,
            failed: i.failed,
            files_processed: i.files_p,
            files_succeeded: i.files_ok,
            files_failed: i.files_bad,
            c2xx: i.c[0],
            c3xx: i.c[1],
            c4xx: i.c[2],
            c5xx: i.c[3],
            codes: i.codes.clone(),
            network_errors: i.network,
            timeouts: i.timeouts,
            file_errors: i.file_errors,
            auth_retries: i.auth_retries,
            bytes: i.bytes,
            rps_now: i.series.last().map_or(rps_avg, |p| p.rps),
            rps_avg,
            elapsed_secs: el,
            eta_secs: (rps_avg > 0.0 && remaining > 0).then(|| remaining as f64 / rps_avg),
            latency,
            series: i.series[skip..].to_vec(),
        }
    }
}
