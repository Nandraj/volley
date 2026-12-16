use crate::prep::*;
use crate::state::*;
use serde::Serialize;
use volley_core::secrets;
use volley_core::*;

#[tauri::command]
pub fn app_info(app: tauri::AppHandle, s: S) -> AppInfo {
    AppInfo { version: app.package_info().version.to_string(), data_dir: s.data_dir.display().to_string(), limits: volley_load::system::limits() }
}

#[tauri::command]
pub fn list_collections(s: S) -> Result<Vec<Collection>, String> {
    let mut v = s.db.lock().unwrap().list_collections().map_err(err)?;
    for c in v.iter_mut() {
        secrets::hydrate(|f| secrets::visit_collection(c, f), &*s.secrets);
    }
    Ok(v)
}

fn refs_of(c: &mut Collection) -> Vec<String> {
    let mut v = vec![];
    secrets::visit_collection(c, &mut |sl| {
        if let Some(r) = sl.secret_ref.clone() {
            v.push(r)
        }
    });
    v
}

#[tauri::command]
pub fn save_collection(s: S, collection: Collection) -> Result<(), String> {
    let mut stored = collection;
    secrets::externalize(|f| secrets::visit_collection(&mut stored, f), &*s.secrets)?;
    s.db.lock().unwrap().save_collection(&stored).map_err(err)
}

#[tauri::command]
pub fn delete_collection(s: S, id: String) -> Result<(), String> {
    if let Some(mut c) = s.db.lock().unwrap().get_collection(&id).map_err(err)? {
        for r in refs_of(&mut c) {
            s.secrets.delete(&r);
        }
    }
    s.db.lock().unwrap().delete_collection(&id).map_err(err)
}

#[tauri::command]
pub fn duplicate_collection(s: S, id: String) -> Result<Collection, String> {
    let mut c = load_collection(&s, &id)?.ok_or("collection not found")?;
    c.regenerate_ids();
    c.name = format!("{} copy", c.name);
    secrets::visit_collection(&mut c, &mut |sl| *sl.secret_ref = None);
    let mut stored = c.clone();
    secrets::externalize(|f| secrets::visit_collection(&mut stored, f), &*s.secrets)?;
    s.db.lock().unwrap().save_collection(&stored).map_err(err)?;
    // return with refs but values restored
    secrets::hydrate(|f| secrets::visit_collection(&mut stored, f), &*s.secrets);
    Ok(stored)
}

#[tauri::command]
pub fn reorder_collections(s: S, ids: Vec<String>) -> Result<(), String> {
    s.db.lock().unwrap().reorder_collections(&ids).map_err(err)
}

#[tauri::command]
pub fn list_environments(s: S) -> Result<Vec<Environment>, String> {
    let mut v = s.db.lock().unwrap().list_environments().map_err(err)?;
    for e in v.iter_mut() {
        secrets::hydrate(|f| secrets::visit_environment(e, f), &*s.secrets);
    }
    Ok(v)
}

#[tauri::command]
pub fn save_environment(s: S, environment: Environment) -> Result<(), String> {
    let mut e = environment;
    secrets::externalize(|f| secrets::visit_environment(&mut e, f), &*s.secrets)?;
    s.db.lock().unwrap().save_environment(&e).map_err(err)
}

#[tauri::command]
pub fn delete_environment(s: S, id: String) -> Result<(), String> {
    if let Some(mut e) = s.db.lock().unwrap().get_environment(&id).map_err(err)? {
        let mut refs = vec![];
        secrets::visit_environment(&mut e, &mut |sl| {
            if let Some(r) = sl.secret_ref.clone() {
                refs.push(r)
            }
        });
        for r in refs {
            s.secrets.delete(&r);
        }
    }
    s.db.lock().unwrap().delete_environment(&id).map_err(err)
}

#[tauri::command]
pub fn list_history(s: S, limit: Option<i64>) -> Result<Vec<serde_json::Value>, String> {
    s.db.lock().unwrap().list_history(limit.unwrap_or(200)).map_err(err)
}
#[tauri::command]
pub fn clear_history(s: S) -> Result<(), String> {
    s.db.lock().unwrap().clear_history().map_err(err)
}

#[tauri::command]
pub fn get_setting(s: S, key: String) -> Result<Option<String>, String> {
    s.db.lock().unwrap().kv_get(&key).map_err(err)
}
#[tauri::command]
pub fn set_setting(s: S, key: String, value: String) -> Result<(), String> {
    s.db.lock().unwrap().kv_set(&key, &value).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStat {
    pub path: String,
    pub exists: bool,
    pub size: u64,
}
/// Existence and size of local files (used to flag missing upload files).
#[tauri::command]
pub fn file_info(paths: Vec<String>) -> Vec<FileStat> {
    paths
        .into_iter()
        .map(|p| match std::fs::metadata(&p) {
            Ok(m) if m.is_file() => FileStat { path: p, exists: true, size: m.len() },
            _ => FileStat { path: p, exists: false, size: 0 },
        })
        .collect()
}

// ---------- globals and vault ----------
#[derive(Serialize, serde::Deserialize)]
pub struct Shared {
    pub globals: Vec<Variable>,
    pub vault: Vec<Variable>,
}

#[tauri::command]
pub fn get_shared(s: S) -> Shared {
    let (globals, vault) = shared_vars(&s);
    Shared { globals, vault }
}

fn ref_list(v: &mut [Variable]) -> Vec<String> {
    let mut out = vec![];
    secrets::visit_variables(v, &mut |sl| {
        if let Some(r) = sl.secret_ref.clone() {
            out.push(r)
        }
    });
    out
}

/// Save global variables and vault entries. Secret values go to the OS keychain; removed ones are deleted from it.
#[tauri::command]
pub fn save_shared(s: S, shared: Shared) -> Result<(), String> {
    use volley_storage::workspace::{GLOBALS_KEY, VAULT_KEY};
    let Shared { mut globals, mut vault } = shared;
    for v in vault.iter_mut() {
        v.secret = true;
        v.key = v.key.trim().to_string();
    }
    for v in globals.iter_mut() {
        v.key = v.key.trim().to_string();
    }
    let mut old_refs = {
        let db = s.db.lock().unwrap();
        let mut g = db.get_vars(GLOBALS_KEY).map_err(err)?;
        let mut v = db.get_vars(VAULT_KEY).map_err(err)?;
        let mut r = ref_list(&mut g);
        r.extend(ref_list(&mut v));
        r
    };
    secrets::externalize(|f| secrets::visit_variables(&mut globals, f), &*s.secrets)?;
    secrets::externalize(|f| secrets::visit_variables(&mut vault, f), &*s.secrets)?;
    let mut keep = ref_list(&mut globals);
    keep.extend(ref_list(&mut vault));
    old_refs.retain(|r| !keep.contains(r));
    {
        let db = s.db.lock().unwrap();
        db.set_vars(GLOBALS_KEY, &globals).map_err(err)?;
        db.set_vars(VAULT_KEY, &vault).map_err(err)?;
    }
    for r in old_refs {
        s.secrets.delete(&r);
    }
    Ok(())
}

// ---------- stored responses ----------
#[tauri::command]
pub fn response_list(s: S, request_id: String, limit: Option<i64>) -> Result<Vec<serde_json::Value>, String> {
    s.db.lock().unwrap().list_responses(&request_id, limit.unwrap_or(100)).map_err(err)
}
#[tauri::command]
pub fn response_get(s: S, id: i64) -> Result<Option<serde_json::Value>, String> {
    s.db.lock().unwrap().get_response(id).map_err(err)
}
#[tauri::command]
pub fn response_delete(s: S, id: i64) -> Result<(), String> {
    s.db.lock().unwrap().delete_response(id).map_err(err)
}
#[tauri::command]
pub fn response_clear(s: S, request_id: Option<String>) -> Result<(), String> {
    let db = s.db.lock().unwrap();
    match request_id {
        Some(r) => db.clear_responses(&r),
        None => db.clear_all_responses(),
    }
    .map_err(err)
}
/// Keep one response by hand (for requests that do not save responses automatically).
#[tauri::command]
pub fn response_store(s: S, request_id: String, result: serde_json::Value) -> Result<i64, String> {
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let db = s.db.lock().unwrap();
    let limit: i64 = db.kv_get("responseHistoryLimit").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(50);
    db.add_response(&request_id, ts, &result, limit).map_err(err)
}

// ---------- open tabs ----------
#[tauri::command]
pub fn tabs_save(s: S, state: serde_json::Value) -> Result<(), String> {
    volley_storage::workspace::save_tabs(&s.db.lock().unwrap(), &*s.secrets, state)
}
#[tauri::command]
pub fn tabs_load(s: S) -> Result<serde_json::Value, String> {
    volley_storage::workspace::load_tabs(&s.db.lock().unwrap(), &*s.secrets)
}
#[tauri::command]
pub fn list_settings(s: S, prefix: String) -> Result<std::collections::HashMap<String, String>, String> {
    s.db.lock().unwrap().list_settings(&prefix).map_err(err)
}
