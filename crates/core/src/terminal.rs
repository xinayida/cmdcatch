use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::models::{AppSettings, ExecutionMode, LaunchOutcome, SafetyWarning, TerminalKind};
use crate::safety::inspect_command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    AppleScript {
        terminal_name: String,
        script: String,
    },
    ShellCommand {
        terminal_name: String,
        command_line: String,
    },
}

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub requested_mode: ExecutionMode,
    pub effective_mode: ExecutionMode,
    pub downgraded_by_safety: bool,
    pub safety_warning: Option<SafetyWarning>,
    pub action: LaunchAction,
}

/// Resolves the effective terminal, applies safety downgrade rules, and builds the launch script.
pub fn build_launch_plan(
    command: &str,
    project_path: Option<&str>,
    requested_mode: ExecutionMode,
    settings: &AppSettings,
) -> LaunchPlan {
    let safety_warning = inspect_command(command);
    let (effective_mode, downgraded_by_safety) =
        if requested_mode == ExecutionMode::Execute && safety_warning.is_some() {
            (ExecutionMode::Prefill, true)
        } else {
            (requested_mode, false)
        };

    let resolved_terminal = resolve_terminal_kind(settings.terminal_kind);

    let action = match resolved_terminal {
        TerminalKind::Iterm2 => LaunchAction::AppleScript {
            terminal_name: "iTerm2".to_string(),
            script: build_iterm2_applescript(
                command,
                project_path,
                effective_mode,
                settings.open_in_new_tab,
            ),
        },
        TerminalKind::Custom if !settings.custom_terminal_template.trim().is_empty() => {
            LaunchAction::ShellCommand {
                terminal_name: "Custom".to_string(),
                command_line: render_custom_template(
                    &settings.custom_terminal_template,
                    command,
                    project_path,
                ),
            }
        }
        _ => LaunchAction::AppleScript {
            terminal_name: "Terminal.app".to_string(),
            script: build_terminal_app_applescript(command, project_path, effective_mode),
        },
    };

    LaunchPlan {
        requested_mode,
        effective_mode,
        downgraded_by_safety,
        safety_warning,
        action,
    }
}

/// Launches the resolved terminal action on macOS (or custom shell command).
pub fn launch_in_terminal(
    command: &str,
    project_path: Option<&str>,
    requested_mode: ExecutionMode,
    settings: &AppSettings,
) -> Result<LaunchOutcome> {
    let plan = build_launch_plan(command, project_path, requested_mode, settings);

    let terminal_used = match &plan.action {
        LaunchAction::AppleScript {
            terminal_name,
            script,
        } => {
            #[cfg(target_os = "macos")]
            {
                let output = Command::new("osascript")
                    .arg("-e")
                    .arg(script)
                    .output()
                    .context("failed to execute osascript")?;
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    anyhow::bail!("osascript failed for {}: {}", terminal_name, stderr.trim());
                }
                terminal_name.clone()
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = script;
                anyhow::bail!(
                    "{} 启动仅支持在 macOS 环境下运行（当前为非 macOS 环境）",
                    terminal_name
                );
            }
        }
        LaunchAction::ShellCommand {
            terminal_name,
            command_line,
        } => {
            Command::new("sh")
                .arg("-c")
                .arg(command_line)
                .spawn()
                .with_context(|| format!("failed to spawn custom terminal command: {}", command_line))?;
            terminal_name.clone()
        }
    };

    Ok(LaunchOutcome {
        requested_mode: plan.requested_mode,
        effective_mode: plan.effective_mode,
        downgraded_by_safety: plan.downgraded_by_safety,
        safety_warning: plan.safety_warning,
        terminal_used,
    })
}

fn resolve_terminal_kind(configured: TerminalKind) -> TerminalKind {
    match configured {
        TerminalKind::Auto => {
            if is_iterm2_installed() {
                TerminalKind::Iterm2
            } else {
                TerminalKind::TerminalApp
            }
        }
        other => other,
    }
}

fn is_iterm2_installed() -> bool {
    Path::new("/Applications/iTerm.app").exists()
        || dirs::home_dir()
            .map(|h| h.join("Applications/iTerm.app").exists())
            .unwrap_or(false)
}

/// Safely single-quotes a string for POSIX sh/zsh.
pub fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Escapes a string for use inside AppleScript double quotes.
pub fn applescript_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// Builds AppleScript for macOS Terminal.app.
///
/// For `Prefill`, uses zsh's `print -z` to place the command directly into the interactive
/// input buffer without executing it, requiring zero Accessibility permissions.
pub fn build_terminal_app_applescript(
    command: &str,
    project_path: Option<&str>,
    mode: ExecutionMode,
) -> String {
    let shell_line = match (project_path, mode) {
        (Some(dir), ExecutionMode::Prefill) => format!(
            "cd {} && print -z {}",
            shell_single_quote(dir),
            shell_single_quote(command)
        ),
        (None, ExecutionMode::Prefill) => format!("print -z {}", shell_single_quote(command)),
        (Some(dir), ExecutionMode::Execute) => {
            format!("cd {} && {}", shell_single_quote(dir), command)
        }
        (None, ExecutionMode::Execute) => command.to_string(),
    };

    format!(
        "tell application \"Terminal\"\n    activate\n    do script \"{}\"\nend tell",
        applescript_escape(&shell_line)
    )
}

/// Builds AppleScript for iTerm2.
///
/// For `Prefill`, uses `write text "..." newline NO` so the command sits ready at the prompt.
pub fn build_iterm2_applescript(
    command: &str,
    project_path: Option<&str>,
    mode: ExecutionMode,
    open_in_new_tab: bool,
) -> String {
    let target_session = if open_in_new_tab {
        "if (count of windows) = 0 then\n        set newWin to (create window with default profile)\n        set targetSession to current session of newWin\n    else\n        tell current window\n            set newTab to (create tab with default profile)\n            set targetSession to current session of newTab\n        end tell\n    end if"
    } else {
        "set newWin to (create window with default profile)\n    set targetSession to current session of newWin"
    };

    let write_block = match (project_path, mode) {
        (Some(dir), ExecutionMode::Prefill) => {
            let cd_cmd = format!("cd {}", shell_single_quote(dir));
            format!(
                "tell targetSession\n        write text \"{}\"\n        write text \"{}\" newline NO\n    end tell",
                applescript_escape(&cd_cmd),
                applescript_escape(command)
            )
        }
        (None, ExecutionMode::Prefill) => {
            format!(
                "tell targetSession\n        write text \"{}\" newline NO\n    end tell",
                applescript_escape(command)
            )
        }
        (Some(dir), ExecutionMode::Execute) => {
            let full = format!("cd {} && {}", shell_single_quote(dir), command);
            format!(
                "tell targetSession\n        write text \"{}\"\n    end tell",
                applescript_escape(&full)
            )
        }
        (None, ExecutionMode::Execute) => {
            format!(
                "tell targetSession\n        write text \"{}\"\n    end tell",
                applescript_escape(command)
            )
        }
    };

    format!(
        "tell application \"iTerm\"\n    activate\n    {}\n    {}\nend tell",
        target_session, write_block
    )
}

pub fn render_custom_template(
    template: &str,
    command: &str,
    project_path: Option<&str>,
) -> String {
    let dir = project_path.unwrap_or("");
    let shell_cmd = match project_path {
        Some(d) => format!("cd {} && {}", shell_single_quote(d), command),
        None => command.to_string(),
    };
    template
        .replace("{dir}", &shell_single_quote(dir))
        .replace("{command}", &shell_single_quote(command))
        .replace("{shell_command}", &shell_single_quote(&shell_cmd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downgrades_execute_to_prefill_on_high_risk_or_placeholder() {
        let mut settings = AppSettings::default();
        settings.terminal_kind = TerminalKind::Iterm2;

        let plan = build_launch_plan(
            "rm -rf ./dist",
            Some("/Users/dev/app"),
            ExecutionMode::Execute,
            &settings,
        );
        assert_eq!(plan.requested_mode, ExecutionMode::Execute);
        assert_eq!(plan.effective_mode, ExecutionMode::Prefill);
        assert!(plan.downgraded_by_safety);
        assert!(plan.safety_warning.is_some());

        if let LaunchAction::AppleScript { script, .. } = plan.action {
            assert!(script.contains("newline NO"));
            assert!(script.contains("cd '/Users/dev/app'"));
        } else {
            panic!("expected AppleScript");
        }
    }

    #[test]
    fn builds_terminal_app_prefill_with_print_z() {
        let mut settings = AppSettings::default();
        settings.terminal_kind = TerminalKind::TerminalApp;

        let plan = build_launch_plan(
            "npm run dev",
            Some("/Users/dev/my app"),
            ExecutionMode::Prefill,
            &settings,
        );
        assert_eq!(plan.effective_mode, ExecutionMode::Prefill);
        assert!(!plan.downgraded_by_safety);

        if let LaunchAction::AppleScript { script, .. } = plan.action {
            assert!(script.contains("print -z 'npm run dev'"));
            assert!(script.contains("cd '/Users/dev/my app'"));
        } else {
            panic!("expected AppleScript");
        }
    }

    #[test]
    fn uncategorized_command_skips_cd() {
        let mut settings = AppSettings::default();
        settings.terminal_kind = TerminalKind::TerminalApp;

        let plan = build_launch_plan("brew update", None, ExecutionMode::Execute, &settings);
        assert_eq!(plan.effective_mode, ExecutionMode::Execute);
        if let LaunchAction::AppleScript { script, .. } = plan.action {
            assert!(!script.contains("cd "));
            assert!(script.contains("do script \"brew update\""));
        } else {
            panic!("expected AppleScript");
        }
    }
}
