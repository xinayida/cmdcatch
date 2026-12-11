mod tray;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use cmdcatch_core::adapter::{AgentAdapter, AntigravityAdapter};
use cmdcatch_core::db::Store;
use cmdcatch_core::models::{
    AppSettings, CommandRecord, ExecutionMode, HookInstallStatus, LaunchOutcome, Project,
};
use cmdcatch_core::terminal::launch_in_terminal;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const TRAY_ID: &str = "cmdcatch-tray";

pub struct AppState {
    pub store: Mutex<Store>,
    pub current_hotkey: Mutex<String>,
}

#[tauri::command]
fn list_projects(state: State<AppState>) -> Result<Vec<Project>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.list_projects().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_commands(
    state: State<AppState>,
    project_id: Option<String>,
    query: Option<String>,
) -> Result<Vec<CommandRecord>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store
        .list_commands(project_id.as_deref(), query.as_deref(), None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn launch_command(
    app: AppHandle,
    state: State<AppState>,
    command_id: String,
    mode: ExecutionMode,
) -> Result<LaunchOutcome, String> {
    let (record, settings) = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let record = store
            .get_command(&command_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("command not found: {}", command_id))?;
        let settings = store.get_settings().map_err(|e| e.to_string())?;
        (record, settings)
    };

    let outcome = launch_in_terminal(
        &record.command,
        record.project_path.as_deref(),
        mode,
        &settings,
    )
    .map_err(|e| e.to_string())?;

    if let Ok(store) = state.store.lock() {
        let _ = store.record_run(&command_id);
        let _ = refresh_tray_menu(&app, &store);
    }

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }

    Ok(outcome)
}

#[tauri::command]
fn toggle_pin(
    app: AppHandle,
    state: State<AppState>,
    command_id: String,
) -> Result<bool, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let pinned = store.toggle_pin(&command_id).map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(pinned)
}

#[tauri::command]
fn update_command(
    app: AppHandle,
    state: State<AppState>,
    command_id: String,
    command: String,
    summary: String,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store
        .update_command(&command_id, &command, &summary)
        .map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(())
}

#[tauri::command]
fn delete_command(
    app: AppHandle,
    state: State<AppState>,
    command_id: String,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.delete_command(&command_id).map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(())
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Result<AppSettings, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get_settings().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<AppState>,
    settings: AppSettings,
) -> Result<(), String> {
    let prev_hotkey = {
        let current = state.current_hotkey.lock().map_err(|e| e.to_string())?;
        current.clone()
    };

    if prev_hotkey != settings.hotkey {
        register_app_hotkey(&app, Some(&prev_hotkey), &settings.hotkey)?;
        if let Ok(mut current) = state.current_hotkey.lock() {
            *current = settings.hotkey.clone();
        }
    }

    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.save_settings(&settings).map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(())
}

#[tauri::command]
fn get_hook_status() -> Result<HookInstallStatus, String> {
    AntigravityAdapter::new()
        .status()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn install_antigravity_hook() -> Result<HookInstallStatus, String> {
    let bin = resolve_hook_binary_path().map_err(|e| e.to_string())?;
    AntigravityAdapter::new()
        .install_hook(&bin)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn uninstall_antigravity_hook() -> Result<HookInstallStatus, String> {
    AntigravityAdapter::new()
        .uninstall_hook()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

fn resolve_hook_binary_path() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    if let Some(dir) = exe.parent() {
        let bundled = dir.join("cmdcatch-hook");
        if bundled.exists() {
            return Ok(bundled);
        }
        // Dev fallback inside Cargo workspace target/{debug,release}/
        for candidate in [
            dir.join("../release/cmdcatch-hook"),
            dir.join("../debug/cmdcatch-hook"),
        ] {
            if candidate.exists() {
                return Ok(candidate.canonicalize().unwrap_or(candidate));
            }
        }
    }
    // Fallback to PATH name or bundled path convention
    Ok(PathBuf::from("cmdcatch-hook"))
}

fn show_main_window(app: &AppHandle, open_settings: bool) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.center();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit("cmdcatch://window-opened", open_settings);
    }
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            show_main_window(app, false);
        }
    }
}

fn refresh_tray_menu(app: &AppHandle, store: &Store) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let menu = tray::build_tray_menu(app, store)?;
        tray.set_menu(Some(menu))?;
    }
    Ok(())
}

fn register_app_hotkey(
    app: &AppHandle,
    old_hotkey: Option<&str>,
    new_hotkey: &str,
) -> Result<(), String> {
    let gs = app.global_shortcut();
    if let Some(old) = old_hotkey {
        if !old.trim().is_empty() {
            let _ = gs.unregister(old);
        }
    }
    if new_hotkey.trim().is_empty() {
        return Ok(());
    }
    gs.on_shortcut(new_hotkey, |app_handle, _shortcut, event| {
        if event.state() == ShortcutState::Pressed {
            toggle_main_window(app_handle);
        }
    })
    .map_err(|e| format!("无法注册快捷键 {}: {}", new_hotkey, e))
}

fn start_db_watcher(app: AppHandle, db_dir: PathBuf) {
    std::thread::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher: RecommendedWatcher = match notify::recommended_watcher(tx) {
            Ok(w) => w,
            Err(_) => return,
        };
        if watcher.watch(&db_dir, RecursiveMode::NonRecursive).is_err() {
            return;
        }

        while rx.recv().is_ok() {
            // Debounce burst of WAL writes from hook-cli.
            std::thread::sleep(Duration::from_millis(180));
            while rx.try_recv().is_ok() {}

            let state = app.state::<AppState>();
            if let Ok(store) = state.store.lock() {
                let _ = refresh_tray_menu(&app, &store);
            }
            let _ = app.emit("cmdcatch://data-changed", ());
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let store = Store::open_default().expect("failed to initialize CmdCatch database");
    let db_dir = store
        .path()
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let initial_settings = store.get_settings().unwrap_or_default();
    let initial_hotkey = initial_settings.hotkey.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState {
            store: Mutex::new(store),
            current_hotkey: Mutex::new(initial_hotkey.clone()),
        })
        .setup(move |app| {
            // Hide Dock icon on macOS so CmdCatch runs cleanly as a menu bar utility.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let initial_menu = {
                let state = app.state::<AppState>();
                let guard = state.store.lock().unwrap();
                tray::build_tray_menu(&handle, &guard)?
            };

            let mut tray_builder = TrayIconBuilder::with_id(TRAY_ID)
                .menu(&initial_menu)
                .show_menu_on_left_click(true)
                .tooltip("CmdCatch — AI 指令捕手")
                .on_menu_event(|app_handle, event| {
                    let id = event.id().as_ref();
                    if id == tray::MENU_OPEN_PANEL {
                        show_main_window(app_handle, false);
                    } else if id == tray::MENU_OPEN_SETTINGS {
                        show_main_window(app_handle, true);
                    } else if id == tray::MENU_QUIT {
                        app_handle.exit(0);
                    } else if let Some(cmd_id) = id.strip_prefix(tray::MENU_CMD_PREFIX) {
                        let state = app_handle.state::<AppState>();
                        let loaded = state.store.lock().ok().and_then(|s| {
                            let rec = s.get_command(cmd_id).ok().flatten()?;
                            let cfg = s.get_settings().ok().unwrap_or_default();
                            Some((rec, cfg))
                        });
                        if let Some((rec, cfg)) = loaded {
                            let _ = launch_in_terminal(
                                &rec.command,
                                rec.project_path.as_deref(),
                                ExecutionMode::Prefill,
                                &cfg,
                            );
                            if let Ok(s) = state.store.lock() {
                                let _ = s.record_run(cmd_id);
                                let _ = refresh_tray_menu(app_handle, &s);
                            }
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            tray_builder.build(app)?;

            let _ = register_app_hotkey(&handle, None, &initial_hotkey);
            start_db_watcher(handle.clone(), db_dir);

            if let Some(win) = app.get_webview_window("main") {
                let win_clone = win.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        let _ = win_clone.hide();
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_projects,
            list_commands,
            launch_command,
            toggle_pin,
            update_command,
            delete_command,
            get_settings,
            save_settings,
            get_hook_status,
            install_antigravity_hook,
            uninstall_antigravity_hook,
            hide_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running CmdCatch desktop application");
}
