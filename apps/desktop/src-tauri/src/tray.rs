use cmdcatch_core::db::Store;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

pub const MENU_OPEN_PANEL: &str = "open_panel";
pub const MENU_OPEN_PENDING: &str = "open_pending";
pub const MENU_ADD_MANUAL_COMMAND: &str = "add_manual_command";
pub const MENU_TOGGLE_AUTO_CAPTURE: &str = "toggle_auto_capture";
pub const MENU_OPEN_SETTINGS: &str = "open_settings";
pub const MENU_QUIT: &str = "quit";
pub const MENU_CMD_PREFIX: &str = "run_cmd::";

/// Builds the native macOS menu bar dropdown listing recent projects and their top commands.
pub fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    store: &Store,
) -> tauri::Result<Menu<R>> {
    let settings = store.get_settings().unwrap_or_default();
    let projects = store.list_projects().unwrap_or_default();
    let pending_count = store.count_pending_captures().unwrap_or(0);

    let menu = Menu::new(app)?;

    if pending_count > 0 {
        let pending_label = format!("待确认抓取指令 ({} 条)…", pending_count);
        let pending_item =
            MenuItem::with_id(app, MENU_OPEN_PENDING, pending_label, true, None::<&str>)?;
        menu.append(&pending_item)?;
    }

    let open_label = format!("打开 CmdCatch 面板  ({})", display_hotkey(&settings.hotkey));
    let open_item = MenuItem::with_id(app, MENU_OPEN_PANEL, open_label, true, None::<&str>)?;
    menu.append(&open_item)?;

    let add_manual_item = MenuItem::with_id(
        app,
        MENU_ADD_MANUAL_COMMAND,
        "手动录入指令…",
        true,
        None::<&str>,
    )?;
    menu.append(&add_manual_item)?;

    let auto_capture_label = if settings.auto_capture_enabled {
        "✓ 自动抓取指令：已开启"
    } else {
        "自动抓取指令：已关闭"
    };
    let toggle_auto_item = MenuItem::with_id(
        app,
        MENU_TOGGLE_AUTO_CAPTURE,
        auto_capture_label,
        true,
        None::<&str>,
    )?;
    menu.append(&toggle_auto_item)?;

    menu.append(&PredefinedMenuItem::separator(app)?)?;

    let active_projects: Vec<_> = projects
        .into_iter()
        .filter(|p| p.command_count > 0)
        .take(settings.max_tray_projects)
        .collect();

    if active_projects.is_empty() {
        let empty = MenuItem::with_id(
            app,
            "empty_placeholder",
            "暂无已收集的指令",
            false,
            None::<&str>,
        )?;
        menu.append(&empty)?;
    } else {
        for proj in active_projects {
            let cmds = store
                .list_commands(
                    Some(&proj.id),
                    None,
                    Some(settings.max_tray_commands_per_project),
                )
                .unwrap_or_default();

            let submenu_title = format!("{} ({})", proj.name, proj.command_count);
            let submenu = Submenu::new(app, submenu_title, true)?;

            for cmd in cmds {
                let first_line = cmd.command.lines().next().unwrap_or("").trim();
                let short_cmd = truncate_label(first_line, 44);
                let pin_mark = if cmd.pinned { "★ " } else { "" };
                let label = if !cmd.summary.is_empty() {
                    format!("{}{} — {}", pin_mark, truncate_label(&cmd.summary, 18), short_cmd)
                } else {
                    format!("{}{}", pin_mark, short_cmd)
                };
                let item_id = format!("{}{}", MENU_CMD_PREFIX, cmd.id);
                let item = MenuItem::with_id(app, item_id, label, true, None::<&str>)?;
                submenu.append(&item)?;
            }

            menu.append(&submenu)?;
        }
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let settings_item = MenuItem::with_id(app, MENU_OPEN_SETTINGS, "偏好设置…", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "退出 CmdCatch", true, None::<&str>)?;
    menu.append(&settings_item)?;
    menu.append(&quit_item)?;

    Ok(menu)
}

fn truncate_label(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

fn display_hotkey(hotkey: &str) -> String {
    hotkey
        .replace("CommandOrControl", "⌘")
        .replace("CmdOrCtrl", "⌘")
        .replace("Control", "⌃")
        .replace("Ctrl", "⌃")
        .replace("Command", "⌘")
        .replace("Cmd", "⌘")
        .replace("Super", "⌘")
        .replace("Meta", "⌘")
        .replace("Shift", "⇧")
        .replace("Alt", "⌥")
        .replace("Option", "⌥")
        .replace('+', "")
}
