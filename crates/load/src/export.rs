//! CSV / JSON export of run results (streamed from SQLite).
use volley_storage::db::Conn as Connection;
use serde_json::{json, Value};
use std::io::Write;
use volley_storage::runs::{self, RowQuery, RunMeta, RunRow};

/// Neutralise spreadsheet formula injection: cells starting with = + - @ (or tab/CR) get a leading quote.
pub fn csv_cell(s: &str) -> String {
    let danger = s.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let s = if danger { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub const HEADER: [&str; 12] = ["call_no", "start_time", "files", "file_size", "method", "url", "status", "duration_ms", "response_bytes", "retries", "error", "response_snippet"];

fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem % 3600 / 60, rem % 60, ms.rem_euclid(1000))
}

fn csv_line(r: &RunRow) -> String {
    let cells = [
        r.call_no.to_string(),
        csv_cell(&iso(r.start_ms)),
        csv_cell(&r.files.join("; ")),
        r.file_size.to_string(),
        csv_cell(&r.method),
        csv_cell(&r.url),
        r.status.map(|s| s.to_string()).unwrap_or_default(),
        format!("{:.2}", r.duration_ms),
        r.resp_bytes.to_string(),
        r.retries.to_string(),
        csv_cell(r.error.as_deref().unwrap_or("")),
        csv_cell(&r.snippet.chars().take(200).collect::<String>()),
    ];
    cells.join(",")
}

pub fn export_csv(c: &Connection, run_id: &str, q: &RowQuery, out: &mut dyn Write) -> Result<u64, String> {
    writeln!(out, "{}", HEADER.join(",")).map_err(|e| e.to_string())?;
    let mut n = 0;
    let mut err = None;
    runs::rows_each(c, run_id, q, |r| {
        if err.is_none() {
            if let Err(e) = writeln!(out, "{}", csv_line(&r)) {
                err = Some(e.to_string());
            }
            n += 1;
        }
    })
    .map_err(|e| e.to_string())?;
    err.map_or(Ok(n), Err)
}

pub fn export_json(c: &Connection, meta: &RunMeta, q: &RowQuery, out: &mut dyn Write) -> Result<u64, String> {
    let e = |e: std::io::Error| e.to_string();
    write!(out, "{{\"run\":{},\"settings\":{},\"summary\":{},\"rows\":[", json!({"id": meta.id, "name": meta.name, "startedAt": meta.started_at, "finishedAt": meta.finished_at, "state": meta.state}), meta.settings, meta.summary.clone().unwrap_or(Value::Null)).map_err(e)?;
    let (mut n, mut err) = (0u64, None);
    runs::rows_each(c, &meta.id, q, |r| {
        if err.is_none() {
            let sep = if n == 0 { "" } else { "," };
            if let Err(x) = write!(out, "{sep}{}", serde_json::to_string(&r).unwrap_or_default()) {
                err = Some(x.to_string());
            }
            n += 1;
        }
    })
    .map_err(|e| e.to_string())?;
    if let Some(x) = err {
        return Err(x);
    }
    write!(out, "]}}").map_err(e)?;
    Ok(n)
}

/// Two-column metric,value CSV built from the run summary.
pub fn export_summary_csv(meta: &RunMeta, out: &mut dyn Write) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    writeln!(out, "metric,value").map_err(e)?;
    let mut rows: Vec<(String, String)> = vec![("run_id".into(), meta.id.clone()), ("state".into(), meta.state.clone())];
    fn flat(prefix: &str, v: &Value, rows: &mut Vec<(String, String)>) {
        match v {
            Value::Object(o) => {
                for (k, x) in o {
                    if k == "series" {
                        continue;
                    }
                    flat(&if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") }, x, rows)
                }
            }
            Value::Null | Value::Array(_) => {}
            Value::String(s) => rows.push((prefix.into(), s.clone())),
            other => rows.push((prefix.into(), other.to_string())),
        }
    }
    flat("settings", &meta.settings, &mut rows);
    if let Some(s) = &meta.summary {
        flat("summary", s, &mut rows);
    }
    for (k, v) in rows {
        writeln!(out, "{},{}", csv_cell(&k), csv_cell(&v)).map_err(e)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formula_injection_escaped() {
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("+cmd"), "'+cmd");
        assert_eq!(csv_cell("-2"), "'-2");
        assert_eq!(csv_cell("@x"), "'@x");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("plain"), "plain");
    }
}
