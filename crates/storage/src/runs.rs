//! Load-run persistence: run metadata and per-call result rows (written in batches).
use rusqlite::{params, params_from_iter, types::Value as SqlVal, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;

type Result<T> = std::result::Result<T, rusqlite::Error>;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunRow {
    pub call_no: i64,
    pub start_ms: i64,
    pub files: Vec<String>,
    pub file_size: i64,
    pub method: String,
    pub url: String,
    pub status: Option<i64>,
    pub duration_ms: f64,
    pub resp_bytes: i64,
    pub retries: i64,
    pub error: Option<String>,
    /// ok | http_error | network | timeout | file | cancelled
    pub kind: String,
    pub snippet: String,
    pub headers: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RunMeta {
    pub id: String,
    pub name: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub state: String,
    pub settings: Value,
    pub summary: Option<Value>,
}

pub fn create_run(c: &Connection, id: &str, name: &str, started_at: i64, settings: &Value) -> Result<()> {
    c.execute("INSERT INTO runs(id,name,started_at,state,settings) VALUES(?,?,?,?,?)", params![id, name, started_at, "running", settings.to_string()])?;
    Ok(())
}
pub fn finish_run(c: &Connection, id: &str, finished_at: i64, state: &str, summary: &Value) -> Result<()> {
    c.execute("UPDATE runs SET finished_at=?, state=?, summary=? WHERE id=?", params![finished_at, state, summary.to_string(), id])?;
    Ok(())
}
pub fn insert_rows(c: &mut Connection, run_id: &str, rows: &[RunRow]) -> Result<()> {
    let tx = c.transaction()?;
    {
        let mut st = tx.prepare_cached("INSERT OR REPLACE INTO run_rows(run_id,call_no,start_ms,files,file_size,method,url,status,duration_ms,resp_bytes,retries,error,kind,snippet,headers) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
        for r in rows {
            st.execute(params![run_id, r.call_no, r.start_ms, serde_json::to_string(&r.files).unwrap_or_default(), r.file_size, r.method, r.url, r.status, r.duration_ms, r.resp_bytes, r.retries, r.error, r.kind, r.snippet, r.headers])?;
        }
    }
    tx.commit()
}
fn meta_from(r: &rusqlite::Row) -> Result<RunMeta> {
    Ok(RunMeta {
        id: r.get(0)?,
        name: r.get(1)?,
        started_at: r.get(2)?,
        finished_at: r.get(3)?,
        state: r.get(4)?,
        settings: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
        summary: r.get::<_, Option<String>>(6)?.and_then(|s| serde_json::from_str(&s).ok()),
    })
}
pub fn list_runs(c: &Connection) -> Result<Vec<RunMeta>> {
    let mut st = c.prepare("SELECT id,name,started_at,finished_at,state,settings,summary FROM runs ORDER BY started_at DESC")?;
    let v = st.query_map([], meta_from)?.collect::<Result<Vec<_>>>()?;
    Ok(v)
}
pub fn get_run(c: &Connection, id: &str) -> Result<Option<RunMeta>> {
    let mut st = c.prepare("SELECT id,name,started_at,finished_at,state,settings,summary FROM runs WHERE id=?")?;
    let mut it = st.query_map([id], meta_from)?;
    it.next().transpose()
}
pub fn delete_run(c: &Connection, id: &str) -> Result<()> {
    c.execute("DELETE FROM run_rows WHERE run_id=?", [id])?;
    c.execute("DELETE FROM runs WHERE id=?", [id])?;
    Ok(())
}
/// Runs left "running" by a crash are marked interrupted.
pub fn mark_interrupted(c: &Connection) -> Result<()> {
    c.execute("UPDATE runs SET state='interrupted' WHERE state='running'", [])?;
    Ok(())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RowQuery {
    #[serde(default)]
    pub offset: i64,
    #[serde(default = "lim")]
    pub limit: i64,
    #[serde(default)]
    pub sort_by: Option<String>,
    #[serde(default)]
    pub desc: bool,
    /// all | 2xx | 3xx | 4xx | 5xx | errors | failed
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
}
fn lim() -> i64 {
    100
}
impl Default for RowQuery {
    fn default() -> Self {
        RowQuery { offset: 0, limit: lim(), sort_by: None, desc: false, filter: None, search: None }
    }
}

fn where_clause(q: &RowQuery, run_id: &str) -> (String, Vec<SqlVal>) {
    let mut w = String::from("run_id=?");
    let mut p: Vec<SqlVal> = vec![run_id.to_string().into()];
    match q.filter.as_deref() {
        Some("2xx") => w.push_str(" AND status BETWEEN 200 AND 299"),
        Some("3xx") => w.push_str(" AND status BETWEEN 300 AND 399"),
        Some("4xx") => w.push_str(" AND status BETWEEN 400 AND 499"),
        Some("5xx") => w.push_str(" AND status BETWEEN 500 AND 599"),
        Some("errors") => w.push_str(" AND kind IN ('network','timeout','file')"),
        Some("failed") => w.push_str(" AND (kind <> 'ok')"),
        _ => {}
    }
    if let Some(s) = q.search.as_deref().filter(|s| !s.is_empty()) {
        let like = format!("%{}%", s.replace('%', "\\%").replace('_', "\\_"));
        w.push_str(" AND (url LIKE ? ESCAPE '\\' OR files LIKE ? ESCAPE '\\' OR error LIKE ? ESCAPE '\\' OR snippet LIKE ? ESCAPE '\\' OR CAST(status AS TEXT) LIKE ? OR CAST(call_no AS TEXT) = ?)");
        for _ in 0..5 {
            p.push(like.clone().into());
        }
        p.push(s.to_string().into());
    }
    (w, p)
}

fn order(q: &RowQuery) -> String {
    let col = match q.sort_by.as_deref() {
        Some("startMs") => "start_ms",
        Some("fileSize") => "file_size",
        Some("method") => "method",
        Some("url") => "url",
        Some("status") => "status",
        Some("durationMs") => "duration_ms",
        Some("respBytes") => "resp_bytes",
        Some("retries") => "retries",
        Some("error") => "error",
        _ => "call_no",
    };
    format!("{col} {}, call_no ASC", if q.desc { "DESC" } else { "ASC" })
}

fn row_from(r: &rusqlite::Row) -> Result<RunRow> {
    Ok(RunRow {
        call_no: r.get(0)?,
        start_ms: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
        files: serde_json::from_str(&r.get::<_, Option<String>>(2)?.unwrap_or_default()).unwrap_or_default(),
        file_size: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
        method: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
        url: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
        status: r.get(6)?,
        duration_ms: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
        resp_bytes: r.get::<_, Option<i64>>(8)?.unwrap_or(0),
        retries: r.get::<_, Option<i64>>(9)?.unwrap_or(0),
        error: r.get(10)?,
        kind: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
        snippet: r.get::<_, Option<String>>(12)?.unwrap_or_default(),
        headers: r.get(13)?,
    })
}
const COLS: &str = "call_no,start_ms,files,file_size,method,url,status,duration_ms,resp_bytes,retries,error,kind,snippet,headers";

pub fn rows_page(c: &Connection, run_id: &str, q: &RowQuery) -> Result<(Vec<RunRow>, i64)> {
    let (w, p) = where_clause(q, run_id);
    let total: i64 = c.query_row(&format!("SELECT COUNT(*) FROM run_rows WHERE {w}"), params_from_iter(p.iter()), |r| r.get(0))?;
    let sql = format!("SELECT {COLS} FROM run_rows WHERE {w} ORDER BY {} LIMIT {} OFFSET {}", order(q), q.limit.clamp(1, 5000), q.offset.max(0));
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map(params_from_iter(p.iter()), row_from)?.collect::<Result<Vec<_>>>()?;
    Ok((rows, total))
}

/// Stream every matching row (for export) without loading them all.
pub fn rows_each(c: &Connection, run_id: &str, q: &RowQuery, mut f: impl FnMut(RunRow)) -> Result<()> {
    let (w, p) = where_clause(q, run_id);
    let sql = format!("SELECT {COLS} FROM run_rows WHERE {w} ORDER BY {}", order(q));
    let mut st = c.prepare(&sql)?;
    let mut rows = st.query(params_from_iter(p.iter()))?;
    while let Some(r) = rows.next()? {
        f(row_from(r)?);
    }
    Ok(())
}

pub fn failed_rows(c: &Connection, run_id: &str) -> Result<Vec<RunRow>> {
    let mut v = Vec::new();
    rows_each(c, run_id, &RowQuery { filter: Some("failed".into()), ..Default::default() }, |r| v.push(r))?;
    Ok(v)
}

pub fn count_rows(c: &Connection, run_id: &str) -> Result<i64> {
    c.query_row("SELECT COUNT(*) FROM run_rows WHERE run_id=?", [run_id], |r| r.get(0))
}
