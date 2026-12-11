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
