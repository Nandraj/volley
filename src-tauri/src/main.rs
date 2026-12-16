#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod cmd_data;
mod cmd_http;
mod cmd_io;
mod cmd_load;
mod prep;
mod state;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::Manager;
use volley_storage::Db;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir().expect("app data dir");
            std::fs::create_dir_all(dir.join("runs")).ok();
            std::fs::create_dir_all(dir.join("cache")).ok();
            let db_path = dir.join("volley.db");
            let db = Db::open(&db_path).expect("open database");
            let _ = volley_storage::runs::mark_interrupted(&db.conn);
            // clear stale response spool files
            if let Ok(rd) = std::fs::read_dir(dir.join("cache")) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let secrets: Arc<dyn volley_core::secrets::SecretStore> = Arc::new(state::Keychain);
            app.manage(Arc::new(state::Inner {
                data_dir: dir,
                db_path,
                db: Mutex::new(db),
                secrets,
                sends: Mutex::default(),
                spools: Mutex::default(),
                previews: Mutex::default(),
                tokens: Mutex::new(HashMap::new()),
                active: Mutex::default(),
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cmd_data::app_info,
            cmd_data::list_collections,
            cmd_data::save_collection,
            cmd_data::delete_collection,
            cmd_data::duplicate_collection,
            cmd_data::reorder_collections,
            cmd_data::list_environments,
            cmd_data::save_environment,
            cmd_data::delete_environment,
            cmd_data::list_history,
            cmd_data::clear_history,
            cmd_data::get_setting,
            cmd_data::set_setting,
            cmd_data::file_info,
            cmd_data::get_shared,
            cmd_data::save_shared,
            cmd_data::response_list,
            cmd_data::response_get,
            cmd_data::response_delete,
            cmd_data::response_clear,
            cmd_data::response_store,
            cmd_data::tabs_save,
            cmd_data::tabs_load,
            cmd_data::list_settings,
            cmd_http::send_request,
            cmd_http::cancel_send,
            cmd_http::save_response,
            cmd_http::run_all,
            cmd_http::test_login,
            cmd_http::curl_parse,
            cmd_http::curl_export,
            cmd_io::import_preview,
            cmd_io::import_commit,
            cmd_io::export_collection,
            cmd_io::export_environment,
            cmd_load::load_preflight,
            cmd_load::load_start,
            cmd_load::load_pause,
            cmd_load::load_resume,
            cmd_load::load_stop,
            cmd_load::load_state,
            cmd_load::runs_list,
            cmd_load::run_get,
            cmd_load::run_rows,
            cmd_load::run_delete,
            cmd_load::run_export,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Volley");
}
