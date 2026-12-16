//! Shared variables (globals and vault), stored response history and open-tab persistence.
use crate::db::{Db, Result};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use volley_core::secrets::{self, SecretStore};
use volley_core::{new_id, Request, Variable};

/// Largest response body kept per stored response.
const MAX_STORED_BODY: usize = 2 * 1024 * 1024;
/// Upper bound on stored responses across all requests (oldest are dropped first).
const MAX_STORED_TOTAL: i64 = 5000;

pub const GLOBALS_KEY: &str = "globals";
pub const VAULT_KEY: &str = "vault";

impl Db {
    pub fn get_vars(&self, key: &str) -> Result<Vec<Variable>> {
        match self.kv_get(key)? {
            Some(s) => Ok(serde_json::from_str(&s)?),
            None => Ok(vec![]),
        }
    }
    pub fn set_vars(&self, key: &str, vars: &[Variable]) -> Result<()> {
        self.kv_set(key, &serde_json::to_string(vars)?)
    }
    pub fn list_settings(&self, prefix: &str) -> Result<HashMap<String, String>> {
        let mut st = self.conn.prepare("SELECT key,value FROM kv WHERE substr(key,1,?)=?")?;
        let rows = st.query_map(params![prefix.chars().count() as i64, prefix], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Store one response (a serialized send result) for a request and trim old ones.
    /// Returns the new row id.
    pub fn add_response(&self, request_id: &str, ts: i64, doc: &Value, keep: i64) -> Result<i64> {
        let mut doc = doc.clone();
        if let Some(body) = doc.pointer_mut("/response/body") {
            if let Some(t) = body.as_str() {
                if t.len() > MAX_STORED_BODY {
                    let mut end = MAX_STORED_BODY;
                    while !t.is_char_boundary(end) {
                        end -= 1;
                    }
                    *body = Value::String(t[..end].to_string());
                    doc["response"]["bodyTruncated"] = json!(true);
                }
            }
        }
        let method = doc.pointer("/request/method").and_then(|v| v.as_str()).map(str::to_string);
        let url = doc.pointer("/request/url").and_then(|v| v.as_str()).map(str::to_string);
        let status = doc.pointer("/response/status").and_then(|v| v.as_i64());
        let dur = doc.pointer("/response/durationMs").and_then(|v| v.as_f64());
        let size = doc.pointer("/response/size").and_then(|v| v.as_i64());
        self.conn.execute(
            "INSERT INTO responses(request_id,ts,method,url,status,duration_ms,size,doc) VALUES(?,?,?,?,?,?,?,?)",
            params![request_id, ts, method, url, status, dur, size, doc.to_string()],
        )?;
        let id = self.conn.last_insert_rowid();
        let keep = keep.max(1);
        self.conn.execute(
            "DELETE FROM responses WHERE request_id=?1 AND id NOT IN (SELECT id FROM responses WHERE request_id=?1 ORDER BY id DESC LIMIT ?2)",
            params![request_id, keep],
        )?;
        self.conn.execute("DELETE FROM responses WHERE id NOT IN (SELECT id FROM responses ORDER BY id DESC LIMIT ?)", [MAX_STORED_TOTAL])?;
        Ok(id)
    }
    /// Newest first, without bodies.
    pub fn list_responses(&self, request_id: &str, limit: i64) -> Result<Vec<Value>> {
        let mut st = self.conn.prepare("SELECT id,ts,method,url,status,duration_ms,size FROM responses WHERE request_id=? ORDER BY id DESC LIMIT ?")?;
        let rows = st.query_map(params![request_id, limit], |r| {
            Ok(json!({"id": r.get::<_,i64>(0)?, "ts": r.get::<_,i64>(1)?, "method": r.get::<_,Option<String>>(2)?, "url": r.get::<_,Option<String>>(3)?,
                "status": r.get::<_,Option<i64>>(4)?, "durationMs": r.get::<_,Option<f64>>(5)?, "size": r.get::<_,Option<i64>>(6)?}))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }
    pub fn get_response(&self, id: i64) -> Result<Option<Value>> {
        let d: Option<String> = self.conn.query_row("SELECT doc FROM responses WHERE id=?", [id], |r| r.get(0)).optional()?;
        Ok(d.map(|d| serde_json::from_str(&d)).transpose()?)
    }
    pub fn delete_response(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM responses WHERE id=?", [id])?;
        Ok(())
    }
    pub fn clear_responses(&self, request_id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM responses WHERE request_id=?", [request_id])?;
        Ok(())
    }
    pub fn clear_all_responses(&self) -> Result<()> {
        self.conn.execute("DELETE FROM responses", [])?;
        Ok(())
    }
    pub fn response_count(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM responses", [], |r| r.get(0))?)
    }
}

const TABS_KEY: &str = "openTabs";
const TAB_REFS_KEY: &str = "openTabRefs";

/// Persist the open request tabs, including unsaved drafts. Secret values in a draft's auth go to
/// the keychain under their own `tab-` references so they never reach the database.
pub fn save_tabs(db: &Db, store: &dyn SecretStore, mut state: Value) -> std::result::Result<(), String> {
    let old: Vec<String> = db.kv_get(TAB_REFS_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut new_refs: Vec<String> = vec![];
    let tabs = state.get_mut("tabs").and_then(|t| t.as_array_mut()).ok_or("tabs missing")?;
    tabs.retain_mut(|tab| {
        let Some(draft) = tab.get("draft").cloned() else { return false };
        let Ok(mut req) = serde_json::from_value::<Request>(draft) else { return false };
        secrets::visit_request(&mut req, &mut |s| {
            s.secret_ref.take();
            if s.value.is_empty() {
                return;
            }
            let r = format!("tab-{}", new_id());
            if store.set(&r, s.value).is_ok() {
                new_refs.push(r.clone());
                *s.secret_ref = Some(r);
            }
            s.value.clear();
        });
        tab["draft"] = serde_json::to_value(&req).unwrap_or_default();
        true
    });
    db.kv_set(TABS_KEY, &state.to_string()).map_err(|e| e.to_string())?;
    db.kv_set(TAB_REFS_KEY, &serde_json::to_string(&new_refs).unwrap_or_default()).map_err(|e| e.to_string())?;
    for r in old {
        store.delete(&r);
    }
    Ok(())
}

/// Read the persisted tabs back with secrets restored. Returns `null` when nothing was saved.
pub fn load_tabs(db: &Db, store: &dyn SecretStore) -> std::result::Result<Value, String> {
    let Some(s) = db.kv_get(TABS_KEY).map_err(|e| e.to_string())? else { return Ok(Value::Null) };
    let mut state: Value = serde_json::from_str(&s).map_err(|e| e.to_string())?;
    if let Some(tabs) = state.get_mut("tabs").and_then(|t| t.as_array_mut()) {
        for tab in tabs {
            let Some(draft) = tab.get("draft").cloned() else { continue };
            let Ok(mut req) = serde_json::from_value::<Request>(draft) else { continue };
            secrets::hydrate(|f| secrets::visit_request(&mut req, f), store);
            secrets::visit_request(&mut req, &mut |s| {
                s.secret_ref.take();
            });
            tab["draft"] = serde_json::to_value(&req).unwrap_or_default();
        }
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use volley_core::secrets::MemStore;
    use volley_core::{Auth, Secret};

    fn doc(status: i64, body: &str) -> Value {
        json!({"response": {"status": status, "statusText": "OK", "headers": [], "body": body, "bodyTruncated": false, "isBinary": false, "size": body.len(), "durationMs": 12.5, "assertions": []},
               "error": null, "errorKind": null, "request": {"method": "GET", "url": "http://x/y", "headers": [], "body": ""}, "missingVars": [], "auth": ""})
    }

    #[test]
    fn vars_round_trip_and_settings_prefix() {
        let db = Db::memory().unwrap();
        assert!(db.get_vars(VAULT_KEY).unwrap().is_empty());
        let v = Variable { key: "token".into(), value: String::new(), enabled: true, secret: true, secret_ref: Some("r1".into()), ..Default::default() };
        db.set_vars(VAULT_KEY, &[v.clone()]).unwrap();
        assert_eq!(db.get_vars(VAULT_KEY).unwrap(), vec![v]);
        db.kv_set("keep:a", "1").unwrap();
        db.kv_set("keep:b", "0").unwrap();
        db.kv_set("other", "x").unwrap();
        let m = db.list_settings("keep:").unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m["keep:b"], "0");
    }

    #[test]
    fn responses_are_kept_per_request_and_trimmed() {
        let db = Db::memory().unwrap();
        for i in 0..5 {
            db.add_response("req-a", i, &doc(200 + i, "hello"), 3).unwrap();
        }
        db.add_response("req-b", 9, &doc(404, "nope"), 3).unwrap();
        let a = db.list_responses("req-a", 50).unwrap();
        assert_eq!(a.len(), 3, "only the newest 3 are kept for req-a");
        assert_eq!(a[0]["status"], 204);
        assert_eq!(a[0]["method"], "GET");
        assert_eq!(db.list_responses("req-b", 50).unwrap().len(), 1);
        let full = db.get_response(a[0]["id"].as_i64().unwrap()).unwrap().unwrap();
        assert_eq!(full["response"]["body"], "hello");
        db.delete_response(a[0]["id"].as_i64().unwrap()).unwrap();
        assert_eq!(db.list_responses("req-a", 50).unwrap().len(), 2);
        db.clear_responses("req-a").unwrap();
        assert!(db.list_responses("req-a", 50).unwrap().is_empty());
        assert_eq!(db.response_count().unwrap(), 1);
    }

    #[test]
    fn huge_bodies_are_truncated_on_a_char_boundary() {
        let db = Db::memory().unwrap();
        let big = "é".repeat(MAX_STORED_BODY); // 2 bytes each
        let id = db.add_response("r", 1, &doc(200, &big), 5).unwrap();
        let d = db.get_response(id).unwrap().unwrap();
        assert!(d["response"]["body"].as_str().unwrap().len() <= MAX_STORED_BODY);
        assert_eq!(d["response"]["bodyTruncated"], true);
    }

    #[test]
    fn tabs_keep_drafts_but_not_secrets_in_the_database() {
        let db = Db::memory().unwrap();
        let store = MemStore::default();
        let req = Request { name: "Draft".into(), url: "http://h/".into(), auth: Auth::Bearer { token: Secret { value: "TOPSECRET".into(), secret_ref: Some("collection-owned".into()) }, header: "Authorization".into(), prefix: "Bearer ".into() }, ..Default::default() };
        let state = json!({"active": "k1", "tabs": [
            {"key": "k1", "collectionId": null, "savedJson": "", "sub": "auth", "draft": serde_json::to_value(&req).unwrap()},
            {"key": "k2", "collectionId": null, "savedJson": "", "sub": "params", "draft": {"not": "a request"}},
        ]});
        save_tabs(&db, &store, state).unwrap();
        let raw = db.kv_get(TABS_KEY).unwrap().unwrap();
        assert!(!raw.contains("TOPSECRET"), "secret leaked into the database: {raw}");
        assert!(!raw.contains("collection-owned"));
        assert!(store.get("collection-owned").is_none(), "must never touch the collection's own secret");

        let loaded = load_tabs(&db, &store).unwrap();
        assert_eq!(loaded["active"], "k1");
        assert_eq!(loaded["tabs"].as_array().unwrap().len(), 1, "the unreadable tab is dropped");
        let back: Request = serde_json::from_value(loaded["tabs"][0]["draft"].clone()).unwrap();
        match back.auth {
            Auth::Bearer { token, .. } => {
                assert_eq!(token.value, "TOPSECRET");
                assert_eq!(token.secret_ref, None);
            }
            _ => panic!("auth changed"),
        }
        // saving again removes the previous keychain entries
        let before = store.0.lock().unwrap().len();
        assert_eq!(before, 1);
        save_tabs(&db, &store, json!({"active": null, "tabs": []})).unwrap();
        assert_eq!(store.0.lock().unwrap().len(), 0);
        assert_eq!(load_tabs(&Db::memory().unwrap(), &store).unwrap(), Value::Null);
    }
}
