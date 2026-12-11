use crate::prep::*;
use crate::state::*;
use serde::{Deserialize, Serialize};
use volley_core::secrets;
use volley_core::*;
use volley_storage::db::ImportAction;
use volley_storage::interchange::export::{self, ExportOptions};
use volley_storage::interchange::import::{self, Parsed};
use volley_storage::interchange::Warning;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewOut {
    pub kind: String,
    pub file_name: String,
    pub name: String,
    pub folders: usize,
    pub requests: usize,
    pub variables: usize,
    pub warnings: Vec<Warning>,
    pub error: Option<String>,
    /// Id of an existing collection with the same name.
    pub conflict_id: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub preview_id: String,
    pub items: Vec<PreviewOut>,
}

/// Parse files without touching the database.
#[tauri::command]
pub async fn import_preview(s: S<'_>, paths: Vec<String>) -> Result<Preview, String> {
    let existing: Vec<(String, String)> = s.db.lock().unwrap().list_collections().map_err(err)?.into_iter().map(|c| (c.id, c.name.to_lowercase())).collect();
    let items = tokio::task::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|p| {
                let file_name = std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(p.clone());
                let blank = |error: String| PreviewItem { kind: "error", file_name: file_name.clone(), name: file_name.clone(), folders: 0, requests: 0, variables: 0, warnings: vec![], error: Some(error), conflict_id: None, collection: None, env: None };
                let text = match std::fs::read(&p) {
                    Ok(b) => String::from_utf8_lossy(&b).into_owned(),
                    Err(e) => return blank(format!("Cannot read the file: {e}")),
                };
                match import::parse_any(&text) {
                    Err(e) => blank(e.to_string()),
                    Ok(Parsed::Collection(c)) => {
                        let conflict = existing.iter().find(|(_, n)| *n == c.collection.name.to_lowercase()).map(|(i, _)| i.clone());
                        PreviewItem { kind: "collection", file_name, name: c.collection.name.clone(), folders: c.folders, requests: c.requests, variables: c.variables, warnings: c.warnings, error: None, conflict_id: conflict, collection: Some(c.collection), env: None }
                    }
                    Ok(Parsed::Environment(e, w)) => PreviewItem { kind: "environment", file_name, name: e.name.clone(), folders: 0, requests: 0, variables: e.variables.len(), warnings: w, error: None, conflict_id: None, collection: None, env: Some(e) },
                }
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(err)?;
    let out = items
        .iter()
        .map(|i| PreviewOut { kind: i.kind.into(), file_name: i.file_name.clone(), name: i.name.clone(), folders: i.folders, requests: i.requests, variables: i.variables, warnings: i.warnings.clone(), error: i.error.clone(), conflict_id: i.conflict_id.clone() })
        .collect();
    let id = new_id();
    s.previews.lock().unwrap().insert(id.clone(), items);
    Ok(Preview { preview_id: id, items: out })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub index: usize,
    /// replace | keepBoth | skip
    pub action: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitOut {
    pub collections: usize,
    pub environments: usize,
}

/// Save the previewed items in one transaction. A failure changes nothing.
#[tauri::command]
pub async fn import_commit(s: S<'_>, preview_id: String, decisions: Vec<Decision>) -> Result<CommitOut, String> {
    let items = s.previews.lock().unwrap().remove(&preview_id).ok_or("This import preview has expired. Pick the files again.")?;
    let mut cols: Vec<(Collection, ImportAction)> = vec![];
    let mut envs: Vec<Environment> = vec![];
    let names: Vec<String> = s.db.lock().unwrap().list_collections().map_err(err)?.into_iter().map(|c| c.name.to_lowercase()).collect();
    let mut used = names;
    let mut written: Vec<String> = vec![];
    let fail = |e: String, store: &dyn volley_core::secrets::SecretStore, written: &Vec<String>| -> String {
        for r in written {
            store.delete(r);
        }
        e
    };
    for (i, it) in items.into_iter().enumerate() {
        let action = decisions.iter().find(|d| d.index == i).map(|d| d.action.as_str()).unwrap_or(if it.conflict_id.is_some() { "skip" } else { "keepBoth" });
        if action == "skip" || it.error.is_some() {
            continue;
        }
        if let Some(mut c) = it.collection {
            let act = match (action, it.conflict_id) {
                ("replace", Some(old)) => ImportAction::Replace(old),
                _ => {
                    let base = c.name.clone();
                    let mut n = 2;
                    while used.contains(&c.name.to_lowercase()) {
                        c.name = format!("{base} ({n})");
                        n += 1;
                    }
                    ImportAction::Add
                }
            };
            used.push(c.name.to_lowercase());
            let st = secrets::externalize(|f| secrets::visit_collection(&mut c, f), &*s.secrets);
            secrets::visit_collection(&mut c, &mut |sl| {
                if let Some(r) = sl.secret_ref.clone() {
                    written.push(r)
                }
            });
            if let Err(e) = st {
                return Err(fail(e, &*s.secrets, &written));
            }
            cols.push((c, act));
        } else if let Some(mut e) = it.env {
            let st = secrets::externalize(|f| secrets::visit_environment(&mut e, f), &*s.secrets);
            secrets::visit_environment(&mut e, &mut |sl| {
                if let Some(r) = sl.secret_ref.clone() {
                    written.push(r)
                }
            });
            if let Err(er) = st {
                return Err(fail(er, &*s.secrets, &written));
            }
            envs.push(e);
        }
    }
    let (nc, ne) = (cols.len(), envs.len());
    let res = tokio::task::block_in_place(|| s.db.lock().unwrap().import_batch(&cols, &envs));
    if let Err(e) = res {
        return Err(fail(format!("Import failed and nothing was changed: {e}"), &*s.secrets, &written));
    }
    Ok(CommitOut { collections: nc, environments: ne })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportArgs {
    pub collection_id: String,
    pub folder_id: Option<String>,
    pub include_secrets: bool,
    pub path: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOut {
    pub warnings: Vec<Warning>,
    pub path: String,
}

#[tauri::command]
pub fn export_collection(s: S, args: ExportArgs) -> Result<ExportOut, String> {
    let col = load_collection(&s, &args.collection_id)?.ok_or("collection not found")?;
    let opts = ExportOptions { include_secrets: args.include_secrets };
    let out = match &args.folder_id {
        Some(f) => export::export_folder(&col, f, opts).ok_or("folder not found")?,
        None => export::export_collection(&col, opts),
    };
    std::fs::write(&args.path, serde_json::to_vec_pretty(&out.json).map_err(err)?).map_err(|e| format!("Cannot write the file: {e}"))?;
    Ok(ExportOut { warnings: out.warnings, path: args.path })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportEnvArgs {
    pub env_id: String,
    pub include_secrets: bool,
    pub path: String,
}
#[tauri::command]
pub fn export_environment(s: S, args: ExportEnvArgs) -> Result<ExportOut, String> {
    let env = load_env(&s, &args.env_id)?.ok_or("environment not found")?;
    let out = export::export_environment(&env, ExportOptions { include_secrets: args.include_secrets });
    std::fs::write(&args.path, serde_json::to_vec_pretty(&out.json).map_err(err)?).map_err(|e| format!("Cannot write the file: {e}"))?;
    Ok(ExportOut { warnings: out.warnings, path: args.path })
}
