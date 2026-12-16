use rusqlite::{params, Connection, OptionalExtension};
use volley_core::{Collection, Environment};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("data error: {0}")]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, DbError>;

pub type Conn = Connection;

pub struct Db {
    pub conn: Connection,
}

pub fn init(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS collections(id TEXT PRIMARY KEY, name TEXT NOT NULL, position INTEGER NOT NULL, doc TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS environments(id TEXT PRIMARY KEY, name TEXT NOT NULL, position INTEGER NOT NULL, doc TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, method TEXT, url TEXT, status INTEGER, duration_ms REAL, doc TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS runs(id TEXT PRIMARY KEY, name TEXT, started_at INTEGER NOT NULL, finished_at INTEGER, state TEXT NOT NULL, settings TEXT NOT NULL, summary TEXT);
         CREATE TABLE IF NOT EXISTS run_rows(run_id TEXT NOT NULL, call_no INTEGER NOT NULL, start_ms INTEGER, files TEXT, file_size INTEGER, method TEXT, url TEXT, status INTEGER, duration_ms REAL, resp_bytes INTEGER, retries INTEGER, error TEXT, kind TEXT, snippet TEXT, headers TEXT, PRIMARY KEY(run_id, call_no));
         CREATE INDEX IF NOT EXISTS idx_rows_status ON run_rows(run_id, status);
         CREATE TABLE IF NOT EXISTS responses(id INTEGER PRIMARY KEY AUTOINCREMENT, request_id TEXT NOT NULL, ts INTEGER NOT NULL, method TEXT, url TEXT, status INTEGER, duration_ms REAL, size INTEGER, doc TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS idx_resp_req ON responses(request_id, id);",
    )?;
    Ok(())
}

pub enum ImportAction {
    Add,
    /// Replace the collection with this id, keeping its position.
    Replace(String),
}

impl Db {
    pub fn open(path: &std::path::Path) -> Result<Db> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        init(&conn)?;
        Ok(Db { conn })
    }
    pub fn memory() -> Result<Db> {
        let conn = Connection::open_in_memory()?;
        init(&conn)?;
        Ok(Db { conn })
    }

    pub fn list_collections(&self) -> Result<Vec<Collection>> {
        let mut st = self.conn.prepare("SELECT doc FROM collections ORDER BY position, rowid")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(serde_json::from_str(&r?)?);
        }
        Ok(out)
    }
    pub fn get_collection(&self, id: &str) -> Result<Option<Collection>> {
        let d: Option<String> = self.conn.query_row("SELECT doc FROM collections WHERE id=?", [id], |r| r.get(0)).optional()?;
        Ok(d.map(|d| serde_json::from_str(&d)).transpose()?)
    }
    pub fn collection_id_by_name(&self, name: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT id FROM collections WHERE name=? COLLATE NOCASE", [name], |r| r.get(0)).optional()?)
    }
    pub fn save_collection(&self, c: &Collection) -> Result<()> {
        save_collection_tx(&self.conn, c, None)
    }
    pub fn delete_collection(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM collections WHERE id=?", [id])?;
        Ok(())
    }
    pub fn reorder_collections(&mut self, ids: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE collections SET position=? WHERE id=?", params![i as i64, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Insert/replace several collections and environments atomically. Any failure rolls back everything.
    pub fn import_batch(&mut self, cols: &[(Collection, ImportAction)], envs: &[Environment]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (c, action) in cols {
            match action {
                ImportAction::Add => {
                    // plain INSERT so a duplicate id aborts the whole batch
                    let pos = next_pos(&tx, "collections")?;
                    tx.execute("INSERT INTO collections(id,name,position,doc) VALUES(?,?,?,?)", params![c.id, c.name, pos, serde_json::to_string(c)?])?;
                }
                ImportAction::Replace(old) => {
                    let pos: i64 = tx.query_row("SELECT position FROM collections WHERE id=?", [old], |r| r.get(0)).optional()?.unwrap_or(next_pos(&tx, "collections")?);
                    tx.execute("DELETE FROM collections WHERE id=?", [old])?;
                    tx.execute("INSERT INTO collections(id,name,position,doc) VALUES(?,?,?,?)", params![c.id, c.name, pos, serde_json::to_string(c)?])?;
                }
            }
        }
        for e in envs {
            let pos = next_pos(&tx, "environments")?;
            tx.execute("INSERT INTO environments(id,name,position,doc) VALUES(?,?,?,?)", params![e.id, e.name, pos, serde_json::to_string(e)?])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_environments(&self) -> Result<Vec<Environment>> {
        let mut st = self.conn.prepare("SELECT doc FROM environments ORDER BY position, rowid")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(serde_json::from_str(&r?)?);
        }
        Ok(out)
    }
    pub fn get_environment(&self, id: &str) -> Result<Option<Environment>> {
        let d: Option<String> = self.conn.query_row("SELECT doc FROM environments WHERE id=?", [id], |r| r.get(0)).optional()?;
        Ok(d.map(|d| serde_json::from_str(&d)).transpose()?)
    }
    pub fn save_environment(&self, e: &Environment) -> Result<()> {
        let pos = next_pos(&self.conn, "environments")?;
        self.conn.execute(
            "INSERT INTO environments(id,name,position,doc) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=?2, doc=?4",
            params![e.id, e.name, pos, serde_json::to_string(e)?],
        )?;
        Ok(())
    }
    pub fn delete_environment(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM environments WHERE id=?", [id])?;
        Ok(())
    }

    pub fn add_history(&self, ts: i64, method: &str, url: &str, status: Option<u16>, duration_ms: f64, doc: &serde_json::Value) -> Result<()> {
        self.conn.execute("INSERT INTO history(ts,method,url,status,duration_ms,doc) VALUES(?,?,?,?,?,?)", params![ts, method, url, status, duration_ms, doc.to_string()])?;
        self.conn.execute("DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT 500)", [])?;
        Ok(())
    }
    pub fn list_history(&self, limit: i64) -> Result<Vec<serde_json::Value>> {
        let mut st = self.conn.prepare("SELECT id,ts,method,url,status,duration_ms,doc FROM history ORDER BY id DESC LIMIT ?")?;
        let rows = st.query_map([limit], |r| {
            Ok(serde_json::json!({"id": r.get::<_,i64>(0)?, "ts": r.get::<_,i64>(1)?, "method": r.get::<_,Option<String>>(2)?, "url": r.get::<_,Option<String>>(3)?,
                "status": r.get::<_,Option<i64>>(4)?, "durationMs": r.get::<_,Option<f64>>(5)?, "request": serde_json::from_str::<serde_json::Value>(&r.get::<_,String>(6)?).unwrap_or_default()}))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }
    pub fn clear_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM history", [])?;
        Ok(())
    }

    pub fn kv_get(&self, k: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM kv WHERE key=?", [k], |r| r.get(0)).optional()?)
    }
    pub fn kv_set(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute("INSERT INTO kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![k, v])?;
        Ok(())
    }
}

fn next_pos(conn: &Connection, table: &str) -> Result<i64> {
    Ok(conn.query_row(&format!("SELECT COALESCE(MAX(position)+1,0) FROM {table}"), [], |r| r.get(0))?)
}

pub fn save_collection_tx(conn: &Connection, c: &Collection, pos: Option<i64>) -> Result<()> {
    let pos = match pos {
        Some(p) => p,
        None => next_pos(conn, "collections")?,
    };
    conn.execute(
        "INSERT INTO collections(id,name,position,doc) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=?2, doc=?4",
        params![c.id, c.name, pos, serde_json::to_string(c)?],
    )?;
    Ok(())
}
