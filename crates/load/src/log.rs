use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::Mutex;
use volley_core::http::RequestInfo;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogDetail {
    pub request: Option<RequestInfo>,
    pub response_headers: Vec<(String, String)>,
    pub snippet: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub seq: u64,
    pub ts_ms: i64,
    pub call_no: Option<u64>,
    /// login | file | start | response | retry | error | info
    pub event: String,
    pub file: Option<String>,
    pub status: Option<u16>,
    pub duration_ms: Option<f64>,
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Box<LogDetail>>,
}

/// UI buffer (bounded) plus the complete log on disk.
pub struct LogBuffer {
    pending: Mutex<VecDeque<LogLine>>,
    cap: usize,
    dropped: std::sync::atomic::AtomicU64,
    seq: std::sync::atomic::AtomicU64,
    disk: Mutex<Option<std::io::BufWriter<std::fs::File>>>,
}

impl LogBuffer {
    pub fn new(path: Option<&std::path::Path>, cap: usize) -> Self {
        let disk = path.and_then(|p| std::fs::File::create(p).ok()).map(std::io::BufWriter::new);
        LogBuffer { pending: Mutex::new(VecDeque::new()), cap, dropped: 0.into(), seq: 0.into(), disk: Mutex::new(disk) }
    }
    pub fn push(&self, mut line: LogLine) {
        use std::sync::atomic::Ordering::Relaxed;
        line.seq = self.seq.fetch_add(1, Relaxed);
        if let Some(d) = self.disk.lock().unwrap().as_mut() {
            if let Ok(s) = serde_json::to_string(&line) {
                let _ = writeln!(d, "{s}");
            }
        }
        let mut p = self.pending.lock().unwrap();
        if p.len() >= self.cap {
            p.pop_front();
            self.dropped.fetch_add(1, Relaxed);
        }
        p.push_back(line);
    }
    /// Take lines accumulated since the last drain (newest `max` if the UI cannot keep up);
    /// also returns how many lines were not delivered to the UI so far (they remain in the disk log).
    pub fn drain(&self, max: usize) -> (Vec<LogLine>, u64) {
        let mut p = self.pending.lock().unwrap();
        let skipped = p.len().saturating_sub(max);
        for _ in 0..skipped {
            p.pop_front();
        }
        let v: Vec<_> = p.drain(..).collect();
        let d = self.dropped.fetch_add(skipped as u64, std::sync::atomic::Ordering::Relaxed) + skipped as u64;
        (v, d)
    }
    pub fn flush(&self) {
        if let Some(d) = self.disk.lock().unwrap().as_mut() {
            let _ = d.flush();
        }
    }
}
