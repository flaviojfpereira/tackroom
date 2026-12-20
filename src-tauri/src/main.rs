#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod bridge;
mod bundle;
mod discovery;
mod profiles;
mod store;
#[cfg(test)]
mod tests;
mod transfer;

use discovery::Roots;
use profiles::{Preview, Request};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use store::{Snapshot, Store, error, location};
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
async fn choose_projects(app: tauri::AppHandle, state: Shared<'_>) -> Result<Vec<PathBuf>, String> {
    let mut paths = vec![];
    for folder in app
        .dialog()
        .file()
        .blocking_pick_folders()
        .unwrap_or_default()
    {
        let path = folder.into_path().map_err(error)?;
        paths.push(path.canonicalize().map_err(error)?);
    }
    let store = state.lock().map_err(error)?;
    for path in &paths {
        store.remember(path)?;
    }
    Ok(paths)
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
async fn confirm(token: u32, state: Shared<'_>, app: tauri::AppHandle) -> Result<i64, String> {
    let store = state.lock().map_err(|e| e.to_string())?;
    verify_roots(&store)?;
    let id = store.confirm(token)?;
    let _ = app.emit("saved", ());
    Ok(id)
}

#[tauri::command]
async fn reveal(path: PathBuf) -> Result<(), String> {
    if !path.is_absolute() || !path.exists() {
        return Err("There is no file to show yet".into());
    }
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .status()
        .map(|_| ())
        .map_err(error)
}

/// The app was called Relay before. Take a copy of its data once and leave the original alone.
fn adopt_relay_data(data: &Path) -> Result<(), String> {
    let new = data.join("tackroom.sqlite3");
    let old = data
        .with_file_name("app.relay.harnesses")
        .join("relay.sqlite3");
    if new.exists() || !old.exists() {
        return Ok(());
    }
    let copy = data.join("from-relay.sqlite3");
    let _ = fs::remove_file(&copy);
    rusqlite::Connection::open_with_flags(&old, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| db.execute("VACUUM INTO ?1", [location(&copy).unwrap_or_default()]))
        .map_err(error)?;
    fs::rename(copy, new).map_err(error)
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
        return Err(
            "A tool's settings folder moved. Restart Tackroom to use the new place.".into(),
        );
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
                .open(data.join("tackroom.lock"))?;
            lock.try_lock()?;
            app.manage(lock);
            adopt_relay_data(&data)?;
            let db = rusqlite::Connection::open(data.join("tackroom.sqlite3"))?;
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
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            show_capture,
            choose_projects,
            revision,
            preview,
            manage,
            confirm,
            reveal
        ])
        .build(tauri::generate_context!())
        .expect("Could not launch Tackroom")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event
                && let Some(w) = _app.get_webview_window("main")
            {
                let _ = w.show();
                let _ = w.set_focus();
            }
        });
}
