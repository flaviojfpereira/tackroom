#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod bridge;
mod bundle;
mod discovery;
mod export;
mod mcp;
mod profiles;
mod store;
#[cfg(test)]
mod tests;
mod transfer;

use discovery::Roots;
use profiles::{Preview, Request};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{LazyLock, Mutex, mpsc},
    time::{Duration, Instant},
};
use store::{Snapshot, Store, error, location};
use tauri::{
    Emitter, Manager, State,
    image::Image as TauriImage,
    menu::{Menu, MenuItem, PredefinedMenuItem, SubmenuBuilder},
    tray::TrayIconBuilder,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

type Shared<'a> = State<'a, Mutex<Store>>;

fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray_menu(app: &tauri::AppHandle, store: &Store) -> Result<Menu<tauri::Wry>, String> {
    let snap = store.view("", 0)?;
    let issues = snap
        .inventory
        .files
        .values()
        .filter(|v| v.text.is_some() && v.warning.is_some())
        .count()
        + snap.inventory.alerts.len();
    let status_text = if issues > 0 {
        format!(
            "Profile: {} · {} {}",
            snap.workspace.active_name,
            issues,
            if issues == 1 { "issue" } else { "issues" }
        )
    } else {
        format!("Profile: {}", snap.workspace.active_name)
    };
    let status = MenuItem::with_id(app, "status", &status_text, false, None::<&str>)
        .map_err(error)?;
    let quick = MenuItem::with_id(
        app,
        "quick-rule",
        "Quick rule…",
        true,
        Some("CmdOrCtrl+Shift+Space"),
    )
    .map_err(error)?;

    let mut sub = SubmenuBuilder::new(app, "Switch profile");
    for p in snap.workspace.personal.iter().filter(|p| !p.archived) {
        let label = if p.id == snap.workspace.active {
            format!("✓ {}", p.name)
        } else {
            p.name.clone()
        };
        let item = MenuItem::with_id(
            app,
            format!("profile:{}", p.id),
            &label,
            p.id != snap.workspace.active,
            None::<&str>,
        )
        .map_err(error)?;
        sub = sub.item(&item);
    }
    let switch_menu = sub.build().map_err(error)?;

    let sep1 = PredefinedMenuItem::separator(app).map_err(error)?;
    let open = MenuItem::with_id(app, "open-main", "Open Tackroom", true, None::<&str>)
        .map_err(error)?;
    let sep2 = PredefinedMenuItem::separator(app).map_err(error)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Tackroom", true, Some("CmdOrCtrl+Q"))
        .map_err(error)?;

    Menu::with_items(
        app,
        &[&status, &sep1, &quick, &switch_menu, &open, &sep2, &quit],
    )
    .map_err(error)
}

fn refresh_tray(app: &tauri::AppHandle, store: &Store) {
    if let Some(tray) = app.tray_by_id("tray")
        && let Ok(menu) = build_tray_menu(app, store)
    {
        let _ = tray.set_menu(Some(menu));
    }
}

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
async fn export_setup(
    profile: i64,
    include_secrets: bool,
    app: tauri::AppHandle,
    state: Shared<'_>,
) -> Result<Option<PathBuf>, String> {
    let json = {
        let store = state.lock().map_err(error)?;
        export::export_json(&store, profile, include_secrets)?
    };
    let Some(target) = app
        .dialog()
        .file()
        .set_file_name("setup.tackroom.json")
        .add_filter("Tackroom Setup", &["json"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = target.into_path().map_err(error)?;
    fs::write(&path, json).map_err(error)?;
    Ok(Some(path))
}

#[tauri::command]
async fn import_setup(app: tauri::AppHandle, state: Shared<'_>) -> Result<Option<i64>, String> {
    let Some(file) = app
        .dialog()
        .file()
        .add_filter("Tackroom Setup", &["json"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(error)?;
    let raw = fs::read_to_string(&path).map_err(error)?;
    let store = state.lock().map_err(error)?;
    let id = export::import_json(&store, &raw, "")?;
    refresh_tray(&app, &store);
    let _ = app.emit("saved", ());
    Ok(Some(id))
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
    let store = state.lock().map_err(|e| e.to_string())?;
    store.manage(&req)?;
    refresh_tray(&app, &store);
    let _ = app.emit("saved", ());
    Ok(())
}

#[tauri::command]
async fn confirm(token: u32, state: Shared<'_>, app: tauri::AppHandle) -> Result<i64, String> {
    let store = state.lock().map_err(|e| e.to_string())?;
    verify_roots(&store)?;
    let id = store.confirm(token)?;
    refresh_tray(&app, &store);
    let _ = app.emit("saved", ());
    Ok(id)
}

#[tauri::command]
async fn reveal(path: PathBuf) -> Result<(), String> {
    if !path.is_absolute() || !path.exists() {
        return Err("There is no file to show yet".into());
    }
    Command::new("/usr/bin/open")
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

/// Where the login shell says the tools keep their files. It is asked for these names only.
/// shortcut: a shell that needs longer than the limit is ignored, show a warning if someone hits it.
fn shell_folders(shell: &OsStr, limit: Duration) -> BTreeMap<String, PathBuf> {
    const ASK: &str = r#"echo; /usr/bin/env | /usr/bin/grep -E "^(CLAUDE_CONFIG_DIR|CODEX_HOME|COPILOT_HOME)="; echo tackroom-end"#;
    let mut found = BTreeMap::new();
    let Ok(mut child) = Command::new(shell)
        .args(["-ilc", ASK])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return found;
    };
    let (send, lines) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = send.send(line);
            }
        });
    }
    let end = Instant::now() + limit;
    while let Ok(line) = lines.recv_timeout(end.saturating_duration_since(Instant::now()))
        && line != "tackroom-end"
    {
        if let Some((key, value)) = line.split_once('=') {
            found.insert(key.into(), value.into());
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    found
}

/// An app opened from Finder does not get what the shell sets. One started in a terminal already has it.
static FROM_SHELL: LazyLock<BTreeMap<String, PathBuf>> = LazyLock::new(|| {
    if std::env::var_os("SHLVL").is_some() {
        return BTreeMap::new();
    }
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
    shell_folders(&shell, Duration::from_secs(5))
});

fn resolve_roots(home: PathBuf) -> Roots {
    let config = |key: &str, folder: &str| {
        let p = std::env::var_os(key)
            .map(PathBuf::from)
            .or_else(|| FROM_SHELL.get(key).cloned())
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(folder));
        p.canonicalize().unwrap_or(p)
    };
    Roots {
        claude: config("CLAUDE_CONFIG_DIR", ".claude"),
        codex: config("CODEX_HOME", ".codex"),
        copilot: config("COPILOT_HOME", ".copilot"),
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
    std::thread::spawn(|| LazyLock::force(&FROM_SHELL));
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
            if lock.try_lock().is_err() {
                let _ = Command::new("/usr/bin/osascript")
                    .args(["-e", r#"display alert "Tackroom is already open" message "To use this copy, quit the other one first with ⌘Q.""#])
                    .status();
                std::process::exit(0);
            }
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
            let store = Store::new(roots, db, shortcut)?;
            if let Ok(menu) = build_tray_menu(app.handle(), &store)
                && let Ok(icon) = TauriImage::from_bytes(include_bytes!("../icons/tray.png"))
            {
                let _ = TrayIconBuilder::with_id("tray")
                    .icon(icon)
                    .icon_as_template(true)
                    .tooltip("Tackroom")
                    .menu(&menu)
                    .show_menu_on_left_click(true)
                    .on_menu_event(|app, event| match event.id().as_ref() {
                        "quick-rule" => {
                            let _ = show_capture(app.clone());
                        }
                        "open-main" => show_main(app),
                        "quit" => app.exit(0),
                        id => {
                            if let Some(raw) = id.strip_prefix("profile:")
                                && let Ok(pid) = raw.parse::<i64>()
                            {
                                show_main(app);
                                let _ = app.emit("tray-switch", pid);
                            }
                        }
                    })
                    .build(app);
            }
            app.manage(Mutex::new(store));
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
            export_setup,
            import_setup,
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
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main(_app);
            }
        });
}
