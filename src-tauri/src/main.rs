#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bundle;
mod discovery;
mod profiles;
mod store;
#[cfg(test)]
mod tests;
mod transfer;

use discovery::Roots;
use profiles::{Preview, Request};
use std::{fs, path::PathBuf, sync::Mutex};
use store::{Snapshot, Store};
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

type Shared<'a> = State<'a, Mutex<Store>>;

#[tauri::command]
fn show_capture(app: tauri::AppHandle) -> Result<(), String> {
    let w = app
        .get_webview_window("capture")
        .ok_or("Capture window unavailable")?;
    w.show().map_err(|e| e.to_string())?;
    w.set_focus().map_err(|e| e.to_string())?;
    w.emit("capture-open", ()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn choose_project(
    app: tauri::AppHandle,
    state: Shared<'_>,
) -> Result<Option<PathBuf>, String> {
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = folder
        .into_path()
        .map_err(|e| e.to_string())?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    state.lock().map_err(|e| e.to_string())?.remember(&path)?;
    Ok(Some(path))
}

#[tauri::command]
async fn snapshot(scope: String, profile: i64, state: Shared<'_>) -> Result<Snapshot, String> {
    state
        .lock()
        .map_err(|e| e.to_string())?
        .view(&scope, profile)
}

#[tauri::command]
async fn revision(
    scope: String,
    id: i64,
    path: String,
    state: Shared<'_>,
) -> Result<Option<String>, String> {
    state
        .lock()
        .map_err(|e| e.to_string())?
        .revision(&scope, id, &path)
}

#[tauri::command]
async fn preview(req: Request, state: Shared<'_>) -> Result<Preview, String> {
    let store = state.lock().map_err(|e| e.to_string())?;
    verify_roots(&store)?;
    store.preview(req)
}
#[tauri::command]
async fn manage(req: Request, state: Shared<'_>, app: tauri::AppHandle) -> Result<(), String> {
    state.lock().map_err(|e| e.to_string())?.manage(&req)?;
    let _ = app.emit("saved", ());
    Ok(())
}
#[tauri::command]
async fn confirm(token: u32, state: Shared<'_>, app: tauri::AppHandle) -> Result<(), String> {
    let store = state.lock().map_err(|e| e.to_string())?;
    verify_roots(&store)?;
    store.confirm(token)?;
    let _ = app.emit("saved", ());
    Ok(())
}

fn resolve_roots(home: PathBuf) -> Roots {
    let config = |key: &str, folder: &str| {
        let p = std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(folder));
        p.canonicalize().unwrap_or(p)
    };
    Roots {
        claude: config("CLAUDE_CONFIG_DIR", ".claude"),
        codex: config("CODEX_HOME", ".codex"),
        home,
    }
}

fn verify_roots(store: &Store) -> Result<(), String> {
    if store.roots != resolve_roots(store.roots.home.clone()) {
        return Err("Configuration root moved. Restart Relay to review the new location.".into());
    }
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let home = app.path().home_dir()?.canonicalize()?;
            let roots = resolve_roots(home);
            let data = app.path().app_local_data_dir()?;
            fs::create_dir_all(&data)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
            }
            let lock = fs::File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(data.join("relay.lock"))?;
            lock.try_lock()?;
            app.manage(lock);
            let db = rusqlite::Connection::open(data.join("relay.sqlite3"))?;
            let shortcut = app
                .global_shortcut()
                .on_shortcut("CmdOrCtrl+Shift+Space", |app, _, event| {
                    if event.state() == ShortcutState::Pressed {
                        let _ = show_capture(app.clone());
                    }
                })
                .is_ok();
            app.manage(Mutex::new(Store::new(roots, db, shortcut)?));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "capture" {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            show_capture,
            choose_project,
            revision,
            preview,
            manage,
            confirm
        ])
        .run(tauri::generate_context!())
        .expect("Could not launch Relay");
}
