mod tray;

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use cmdcatch_core::adapter::{AgentAdapter, AntigravityAdapter};
use cmdcatch_core::db::Store;
use cmdcatch_core::models::{
    AppSettings, CommandRecord, ConfirmPendingItem, ExecutionMode, HookInstallStatus,
    LaunchOutcome, PendingCapture, Project,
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
    pub suppress_blur_hide: AtomicBool,
}

#[tauri::command]
fn list_projects(state: State<AppState>) -> Result<Vec<Project>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.list_projects().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_project(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    root_path: Option<String>,
) -> Result<Project, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let project = store
        .create_project(&name, root_path.as_deref())
        .map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(project)
}

#[tauri::command]
async fn pick_project_directory(app: AppHandle) -> Result<Option<String>, String> {
    app.state::<AppState>()
        .suppress_blur_hide
        .store(true, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_always_on_top(false);
    }

    let picked = tauri::async_runtime::spawn_blocking(|| -> Result<Option<String>, String> {
        let output = Command::new("osascript")
            .args([
                "-e",
                "POSIX path of (choose folder with prompt \"选择项目目录\")",
            ])
            .output()
            .map_err(|e| format!("无法打开目录选择器: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("-128") || stderr.to_lowercase().contains("cancel") {
                return Ok(None);
            }
            return Err(format!("选择目录失败: {}", stderr.trim()));
        }

        let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if raw.is_empty() {
            return Ok(None);
        }
        let clean = if raw == "/" {
            raw
        } else {
            raw.trim_end_matches('/').to_string()
        };
        Ok(Some(clean))
    })
    .await
    .map_err(|e| e.to_string())?;

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_always_on_top(true);
        let _ = win.show();
        let _ = win.set_focus();
    }

    let app_for_reset = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        app_for_reset
            .state::<AppState>()
            .suppress_blur_hide
            .store(false, Ordering::SeqCst);
    });

    picked
}

#[tauri::command]
fn move_commands(
    app: AppHandle,
    state: State<AppState>,
    command_ids: Vec<String>,
    target_project_id: String,
) -> Result<usize, String> {
    let mut store = state.store.lock().map_err(|e| e.to_string())?;
    let moved = store
        .move_commands(&command_ids, &target_project_id)
        .map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(moved)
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
fn add_manual_command(
    app: AppHandle,
    state: State<AppState>,
    project_id: String,
    command: String,
    summary: String,
    pinned: bool,
) -> Result<CommandRecord, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let record = store
        .add_manual_command(&project_id, &command, &summary, pinned)
        .map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(record)
}

#[tauri::command]
fn list_pending_captures(state: State<AppState>) -> Result<Vec<PendingCapture>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.list_pending_captures().map_err(|e| e.to_string())
}

#[tauri::command]
fn mark_pending_captures_prompted(state: State<AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store
        .mark_pending_captures_prompted()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn confirm_pending_captures(
    app: AppHandle,
    state: State<AppState>,
    items: Vec<ConfirmPendingItem>,
    clear_ids: Vec<String>,
) -> Result<Vec<CommandRecord>, String> {
    let mut store = state.store.lock().map_err(|e| e.to_string())?;
    let saved = store
        .confirm_pending_captures(&items, &clear_ids)
        .map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(saved)
}

#[tauri::command]
fn discard_pending_captures(
    app: AppHandle,
    state: State<AppState>,
    ids: Vec<String>,
) -> Result<usize, String> {
    let mut store = state.store.lock().map_err(|e| e.to_string())?;
    let deleted = store
        .discard_pending_captures(&ids)
        .map_err(|e| e.to_string())?;
    let _ = refresh_tray_menu(&app, &store);
    Ok(deleted)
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

fn show_pending_capture_window(app: &AppHandle) {
    if !app
        .state::<AppState>()
        .suppress_blur_hide
        .load(Ordering::SeqCst)
    {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.center();
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
    let _ = app.emit("cmdcatch://pending-captures", ());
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

            let mut should_prompt = false;
            let state = app.state::<AppState>();
            if let Ok(store) = state.store.lock() {
                if store.has_unprompted_pending_captures().unwrap_or(false) {
                    let _ = store.mark_pending_captures_prompted();
                    should_prompt = true;
                }
                let _ = refresh_tray_menu(&app, &store);
            }
            let _ = app.emit("cmdcatch://data-changed", ());
            if should_prompt {
                show_pending_capture_window(&app);
            }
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
            suppress_blur_hide: AtomicBool::new(false),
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
                    } else if id == tray::MENU_OPEN_PENDING {
                        show_main_window(app_handle, false);
                        let _ = app_handle.emit("cmdcatch://pending-captures", ());
                    } else if id == tray::MENU_ADD_MANUAL_COMMAND {
                        show_main_window(app_handle, false);
                        let _ = app_handle.emit("cmdcatch://open-manual-add", ());
                    } else if id == tray::MENU_TOGGLE_AUTO_CAPTURE {
                        let state = app_handle.state::<AppState>();
                        let updated = state.store.lock().ok().and_then(|store| {
                            let mut next = store.get_settings().unwrap_or_default();
                            next.auto_capture_enabled = !next.auto_capture_enabled;
                            store.save_settings(&next).ok()?;
                            let _ = refresh_tray_menu(app_handle, &store);
                            Some(next)
                        });
                        if let Some(next) = updated {
                            let _ = app_handle.emit("cmdcatch://settings-changed", next);
                        }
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

            let has_unprompted_on_boot = {
                let state = app.state::<AppState>();
                state
                    .store
                    .lock()
                    .ok()
                    .and_then(|s| s.has_unprompted_pending_captures().ok())
                    .unwrap_or(false)
            };
            if has_unprompted_on_boot {
                let handle_for_boot = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(350));
                    show_pending_capture_window(&handle_for_boot);
                });
            }

            if let Some(win) = app.get_webview_window("main") {
                let win_clone = win.clone();
                let handle_for_blur = handle.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        if !handle_for_blur
                            .state::<AppState>()
                            .suppress_blur_hide
                            .load(Ordering::SeqCst)
                        {
                            let _ = win_clone.hide();
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_projects,
            create_project,
            pick_project_directory,
            list_commands,
            launch_command,
            toggle_pin,
            update_command,
            delete_command,
            add_manual_command,
            list_pending_captures,
            mark_pending_captures_prompted,
            confirm_pending_captures,
            discard_pending_captures,
            move_commands,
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
