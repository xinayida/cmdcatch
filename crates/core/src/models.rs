use serde::{Deserialize, Serialize};

pub const UNCATEGORIZED_PROJECT_ID: &str = "uncategorized";
pub const UNCATEGORIZED_PROJECT_NAME: &str = "未归类";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: Option<String>,
    pub command_count: i64,
    pub last_activity_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SafetyWarning {
    pub has_high_risk: bool,
    pub has_placeholder: bool,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommandRecord {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub project_path: Option<String>,
    pub command: String,
    pub summary: String,
    pub source_agent: String,
    pub conversation_id: Option<String>,
    pub pinned: bool,
    pub seen_count: i64,
    pub run_count: i64,
    pub created_at: String,
    pub last_seen_at: String,
    pub last_run_at: Option<String>,
    pub safety_warning: Option<SafetyWarning>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TerminalKind {
    #[default]
    Auto,
    TerminalApp,
    Iterm2,
    Custom,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    /// Open terminal, cd into project directory, and pre-fill command without pressing Enter.
    Prefill,
    /// Open terminal, cd into project directory, and execute immediately (auto-downgraded on safety warning).
    Execute,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOutcome {
    pub requested_mode: ExecutionMode,
    pub effective_mode: ExecutionMode,
    pub downgraded_by_safety: bool,
    pub safety_warning: Option<SafetyWarning>,
    pub terminal_used: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub hotkey: String,
    pub terminal_kind: TerminalKind,
    pub custom_terminal_template: String,
    pub open_in_new_tab: bool,
    pub max_tray_projects: usize,
    pub max_tray_commands_per_project: usize,
    pub auto_capture_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            hotkey: "Control+Command+K".to_string(),
            terminal_kind: TerminalKind::Auto,
            custom_terminal_template: String::new(),
            open_in_new_tab: false,
            max_tray_projects: 6,
            max_tray_commands_per_project: 5,
            auto_capture_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HookInstallStatus {
    pub agent: String,
    pub installed: bool,
    pub plugin_dir: String,
    pub hook_binary_path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedCommand {
    pub command: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PendingCapture {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub project_path: Option<String>,
    pub command: String,
    pub summary: String,
    pub source_agent: String,
    pub conversation_id: Option<String>,
    pub prompted: bool,
    pub created_at: String,
    pub safety_warning: Option<SafetyWarning>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmPendingItem {
    pub id: String,
    pub project_id: String,
    pub command: String,
    pub summary: String,
}
