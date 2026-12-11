use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::State;
use tokio_util::sync::CancellationToken;
use volley_core::auth::TokenManager;
use volley_core::secrets::SecretStore;
use volley_load::Run;
use volley_storage::interchange::Warning;
use volley_storage::Db;

pub struct PreviewItem {
    pub kind: &'static str,
    pub file_name: String,
    pub name: String,
    pub folders: usize,
    pub requests: usize,
    pub variables: usize,
    pub warnings: Vec<Warning>,
    pub error: Option<String>,
    pub conflict_id: Option<String>,
    pub collection: Option<volley_core::Collection>,
    pub env: Option<volley_core::Environment>,
}

pub struct ActiveRun {
    pub id: String,
    pub run: Arc<Run>,
}

pub struct Inner {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub db: Mutex<Db>,
    pub secrets: Arc<dyn SecretStore>,
    pub sends: Mutex<HashMap<String, CancellationToken>>,
    pub spools: Mutex<HashMap<String, PathBuf>>,
    pub previews: Mutex<HashMap<String, Vec<PreviewItem>>>,
    pub tokens: Mutex<HashMap<String, Arc<TokenManager>>>,
    pub active: Mutex<Option<ActiveRun>>,
}

pub type S<'a> = State<'a, Arc<Inner>>;

pub fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// OS keychain-backed secret store.
pub struct Keychain;
impl SecretStore for Keychain {
    fn get(&self, key: &str) -> Option<String> {
        keyring::Entry::new("volley", key).ok()?.get_password().ok()
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        keyring::Entry::new("volley", key).map_err(|e| e.to_string())?.set_password(value).map_err(|e| format!("could not save to the OS keychain: {e}"))
    }
    fn delete(&self, key: &str) {
        if let Ok(e) = keyring::Entry::new("volley", key) {
            let _ = e.delete_credential();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub limits: volley_load::system::SystemLimits,
}
