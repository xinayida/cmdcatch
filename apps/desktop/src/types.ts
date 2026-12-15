export interface Project {
  id: string;
  name: string;
  rootPath: string | null;
  commandCount: number;
  lastActivityAt: string;
}

export interface SafetyWarning {
  hasHighRisk: boolean;
  hasPlaceholder: boolean;
  reasons: string[];
}

export interface CommandRecord {
  id: string;
  projectId: string;
  projectName: string;
  projectPath: string | null;
  command: string;
  summary: string;
  sourceAgent: string;
  conversationId: string | null;
  pinned: boolean;
  seenCount: number;
  runCount: number;
  createdAt: string;
  lastSeenAt: string;
  lastRunAt: string | null;
  safetyWarning: SafetyWarning | null;
}

export type TerminalKind = "auto" | "terminal_app" | "iterm2" | "custom";
export type ExecutionMode = "prefill" | "execute";

export interface LaunchOutcome {
  requestedMode: ExecutionMode;
  effectiveMode: ExecutionMode;
  downgradedBySafety: boolean;
  safetyWarning: SafetyWarning | null;
  terminalUsed: string;
}

export interface AppSettings {
  hotkey: string;
  terminalKind: TerminalKind;
  customTerminalTemplate: string;
  openInNewTab: boolean;
  maxTrayProjects: number;
  maxTrayCommandsPerProject: number;
  autoCaptureEnabled: boolean;
}

export interface HookInstallStatus {
  agent: string;
  installed: boolean;
  pluginDir: string;
  hookBinaryPath: string | null;
  message: string;
}

export interface PendingCapture {
  id: string;
  projectId: string;
  projectName: string;
  projectPath: string | null;
  command: string;
  summary: string;
  sourceAgent: string;
  conversationId: string | null;
  prompted: boolean;
  createdAt: string;
  safetyWarning: SafetyWarning | null;
}

export interface ConfirmPendingItem {
  id: string;
  projectId: string;
  command: string;
  summary: string;
}
