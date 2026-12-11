use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::models::HookInstallStatus;

pub const ANTIGRAVITY_PLUGIN_NAME: &str = "cmdcatch";

/// Common normalized hook event produced by any Agent adapter.
#[derive(Debug, Clone)]
pub struct HookCaptureEvent {
    pub agent: String,
    pub conversation_id: String,
    pub workspace_paths: Vec<String>,
    pub cwd: Option<String>,
    pub transcript_path: Option<String>,
    pub last_user_input: Option<String>,
}

/// Extension point for supporting additional coding agents (Claude Code, Cursor, Gemini CLI, etc.).
pub trait AgentAdapter {
    fn agent_id(&self) -> &'static str;
    fn parse_hook_stdin(&self, stdin_json: &str) -> Result<HookCaptureEvent>;
    fn install_hook(&self, hook_binary_path: &Path) -> Result<HookInstallStatus>;
    fn uninstall_hook(&self) -> Result<HookInstallStatus>;
    fn status(&self) -> Result<HookInstallStatus>;
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AntigravityHookPayload {
    #[serde(default)]
    conversation_id: String,
    #[serde(default)]
    workspace_paths: Vec<String>,
    #[serde(default)]
    transcript_path: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    last_user_input: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PluginManifest {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

pub struct AntigravityAdapter {
    plugins_root: PathBuf,
}

impl Default for AntigravityAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl AntigravityAdapter {
    pub fn new() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            plugins_root: home.join(".gemini").join("config").join("plugins"),
        }
    }

    pub fn with_plugins_root(plugins_root: PathBuf) -> Self {
        Self { plugins_root }
    }

    pub fn plugin_dir(&self) -> PathBuf {
        self.plugins_root.join(ANTIGRAVITY_PLUGIN_NAME)
    }
}

impl AgentAdapter for AntigravityAdapter {
    fn agent_id(&self) -> &'static str {
        "antigravity"
    }

    fn parse_hook_stdin(&self, stdin_json: &str) -> Result<HookCaptureEvent> {
        let payload: AntigravityHookPayload = serde_json::from_str(stdin_json)
            .context("failed to parse Antigravity hook stdin JSON")?;

        Ok(HookCaptureEvent {
            agent: self.agent_id().to_string(),
            conversation_id: payload.conversation_id,
            workspace_paths: payload.workspace_paths,
            cwd: payload.cwd,
            transcript_path: payload.transcript_path,
            last_user_input: payload.last_user_input,
        })
    }

    fn install_hook(&self, hook_binary_path: &Path) -> Result<HookInstallStatus> {
        let plugin_dir = self.plugin_dir();
        fs::create_dir_all(&plugin_dir).with_context(|| {
            format!("failed to create plugin directory {}", plugin_dir.display())
        })?;

        let manifest = PluginManifest {
            name: ANTIGRAVITY_PLUGIN_NAME.to_string(),
            description: Some(
                "Automatically captures CLI commands from AI replies into CmdCatch".to_string(),
            ),
        };
        fs::write(
            plugin_dir.join("plugin.json"),
            serde_json::to_string_pretty(&manifest)?,
        )?;

        let bin_str = hook_binary_path.to_string_lossy().to_string();
        let quoted_cmd = format!("\"{}\" --agent antigravity", bin_str.replace('"', "\\\""));

        let hooks_json = serde_json::json!({
            "cmdcatch-stop-capture": {
                "enabled": true,
                "Stop": [
                    {
                        "type": "command",
                        "command": quoted_cmd,
                        "timeout": 5
                    }
                ]
            }
        });
        fs::write(
            plugin_dir.join("hooks.json"),
            serde_json::to_string_pretty(&hooks_json)?,
        )?;

        Ok(HookInstallStatus {
            agent: self.agent_id().to_string(),
            installed: true,
            plugin_dir: plugin_dir.to_string_lossy().to_string(),
            hook_binary_path: Some(bin_str),
            message: "Antigravity Hook 插件已安装生效".to_string(),
        })
    }

    fn uninstall_hook(&self) -> Result<HookInstallStatus> {
        let plugin_dir = self.plugin_dir();
        if plugin_dir.exists() {
            fs::remove_dir_all(&plugin_dir).with_context(|| {
                format!("failed to remove plugin directory {}", plugin_dir.display())
            })?;
        }

        Ok(HookInstallStatus {
            agent: self.agent_id().to_string(),
            installed: false,
            plugin_dir: plugin_dir.to_string_lossy().to_string(),
            hook_binary_path: None,
            message: "Antigravity Hook 插件已卸载".to_string(),
        })
    }

    fn status(&self) -> Result<HookInstallStatus> {
        let plugin_dir = self.plugin_dir();
        let hooks_file = plugin_dir.join("hooks.json");
        let plugin_file = plugin_dir.join("plugin.json");

        if !hooks_file.exists() || !plugin_file.exists() {
            return Ok(HookInstallStatus {
                agent: self.agent_id().to_string(),
                installed: false,
                plugin_dir: plugin_dir.to_string_lossy().to_string(),
                hook_binary_path: None,
                message: "尚未安装 Antigravity Hook 插件".to_string(),
            });
        }

        let content = fs::read_to_string(&hooks_file)?;
        let parsed: serde_json::Value = serde_json::from_str(&content)?;
        let cmd_str = parsed
            .get("cmdcatch-stop-capture")
            .and_then(|h| h.get("Stop"))
            .and_then(|s| s.get(0))
            .and_then(|h| h.get("command"))
            .and_then(|c| c.as_str())
            .map(ToString::to_string);

        Ok(HookInstallStatus {
            agent: self.agent_id().to_string(),
            installed: true,
            plugin_dir: plugin_dir.to_string_lossy().to_string(),
            hook_binary_path: cmd_str,
            message: "Antigravity Hook 插件运行中".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn installs_checks_and_uninstalls_antigravity_plugin() {
        let dir = tempdir().unwrap();
        let adapter = AntigravityAdapter::with_plugins_root(dir.path().to_path_buf());

        let before = adapter.status().unwrap();
        assert!(!before.installed);

        let fake_bin = PathBuf::from("/Applications/CmdCatch.app/Contents/MacOS/cmdcatch-hook");
        let installed = adapter.install_hook(&fake_bin).unwrap();
        assert!(installed.installed);
        assert!(adapter.plugin_dir().join("plugin.json").exists());
        assert!(adapter.plugin_dir().join("hooks.json").exists());

        let check = adapter.status().unwrap();
        assert!(check.installed);
        assert!(check
            .hook_binary_path
            .unwrap()
            .contains("cmdcatch-hook"));

        let removed = adapter.uninstall_hook().unwrap();
        assert!(!removed.installed);
        assert!(!adapter.plugin_dir().exists());
    }
}
