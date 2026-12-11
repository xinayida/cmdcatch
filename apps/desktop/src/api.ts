import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  CommandRecord,
  ExecutionMode,
  HookInstallStatus,
  LaunchOutcome,
  Project,
} from "./types";

const isTauriEnv = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// Browser preview fallback data so `pnpm dev:web` works outside Tauri.
let mockSettings: AppSettings = {
  hotkey: "CommandOrControl+Shift+K",
  terminalKind: "auto",
  customTerminalTemplate: "",
  openInNewTab: false,
  maxTrayProjects: 6,
  maxTrayCommandsPerProject: 5,
};

let mockHookInstalled = false;

let mockCommands: CommandRecord[] = [
  {
    id: "mock-1",
    projectId: "proj_cmdcatch",
    projectName: "cmdcatch",
    projectPath: "/Users/wangwei/workspace/project/cmdcatch",
    command: "pnpm --dir apps/desktop tauri dev",
    summary: "启动 CmdCatch 桌面端开发模式",
    sourceAgent: "antigravity",
    conversationId: "demo-conv-1",
    pinned: true,
    seenCount: 4,
    runCount: 2,
    createdAt: new Date().toISOString(),
    lastSeenAt: new Date().toISOString(),
    lastRunAt: new Date().toISOString(),
    safetyWarning: null,
  },
  {
    id: "mock-2",
    projectId: "proj_cmdcatch",
    projectName: "cmdcatch",
    projectPath: "/Users/wangwei/workspace/project/cmdcatch",
    command: "git checkout -b <feature-branch>",
    summary: "创建并切换到新特性分支",
    sourceAgent: "antigravity",
    conversationId: "demo-conv-1",
    pinned: false,
    seenCount: 1,
    runCount: 0,
    createdAt: new Date().toISOString(),
    lastSeenAt: new Date().toISOString(),
    lastRunAt: null,
    safetyWarning: {
      hasHighRisk: false,
      hasPlaceholder: true,
      reasons: ["包含待替换占位符 (<...>)"],
    },
  },
  {
    id: "mock-3",
    projectId: "uncategorized",
    projectName: "未归类",
    projectPath: null,
    command: "brew update && brew upgrade",
    summary: "更新 Homebrew 与已安装工具",
    sourceAgent: "antigravity",
    conversationId: "demo-conv-2",
    pinned: false,
    seenCount: 2,
    runCount: 1,
    createdAt: new Date().toISOString(),
    lastSeenAt: new Date().toISOString(),
    lastRunAt: null,
    safetyWarning: null,
  },
];

export async function listProjects(): Promise<Project[]> {
  if (!isTauriEnv()) {
    const map = new Map<string, Project>();
    for (const cmd of mockCommands) {
      const existing = map.get(cmd.projectId);
      if (existing) {
        existing.commandCount += 1;
      } else {
        map.set(cmd.projectId, {
          id: cmd.projectId,
          name: cmd.projectName,
          rootPath: cmd.projectPath,
          commandCount: 1,
          lastActivityAt: cmd.lastSeenAt,
        });
      }
    }
    return Array.from(map.values());
  }
  return invoke<Project[]>("list_projects");
}

export async function listCommands(
  projectId: string | null,
  query: string
): Promise<CommandRecord[]> {
  if (!isTauriEnv()) {
    const q = query.trim().toLowerCase();
    return mockCommands
      .filter((c) => !projectId || projectId === "all" || c.projectId === projectId)
      .filter(
        (c) =>
          !q ||
          c.command.toLowerCase().includes(q) ||
          c.summary.toLowerCase().includes(q) ||
          c.projectName.toLowerCase().includes(q)
      )
      .sort((a, b) => Number(b.pinned) - Number(a.pinned));
  }
  return invoke<CommandRecord[]>("list_commands", {
    projectId: projectId === "all" ? null : projectId,
    query: query.trim() || null,
  });
}

export async function launchCommand(
  commandId: string,
  mode: ExecutionMode
): Promise<LaunchOutcome> {
  if (!isTauriEnv()) {
    const cmd = mockCommands.find((c) => c.id === commandId);
    const downgraded = mode === "execute" && Boolean(cmd?.safetyWarning);
    return {
      requestedMode: mode,
      effectiveMode: downgraded ? "prefill" : mode,
      downgradedBySafety: downgraded,
      safetyWarning: cmd?.safetyWarning ?? null,
      terminalUsed: "Browser Preview",
    };
  }
  return invoke<LaunchOutcome>("launch_command", { commandId, mode });
}

export async function togglePin(commandId: string): Promise<boolean> {
  if (!isTauriEnv()) {
    const target = mockCommands.find((c) => c.id === commandId);
    if (target) target.pinned = !target.pinned;
    return target?.pinned ?? false;
  }
  return invoke<boolean>("toggle_pin", { commandId });
}

export async function updateCommand(
  commandId: string,
  command: string,
  summary: string
): Promise<void> {
  if (!isTauriEnv()) {
    const target = mockCommands.find((c) => c.id === commandId);
    if (target) {
      target.command = command;
      target.summary = summary;
    }
    return;
  }
  return invoke("update_command", { commandId, command, summary });
}

export async function deleteCommand(commandId: string): Promise<void> {
  if (!isTauriEnv()) {
    mockCommands = mockCommands.filter((c) => c.id !== commandId);
    return;
  }
  return invoke("delete_command", { commandId });
}

export async function getSettings(): Promise<AppSettings> {
  if (!isTauriEnv()) return { ...mockSettings };
  return invoke<AppSettings>("get_settings");
}

export async function saveSettings(settings: AppSettings): Promise<void> {
  if (!isTauriEnv()) {
    mockSettings = { ...settings };
    return;
  }
  return invoke("save_settings", { settings });
}

export async function getHookStatus(): Promise<HookInstallStatus> {
  if (!isTauriEnv()) {
    return {
      agent: "antigravity",
      installed: mockHookInstalled,
      pluginDir: "~/.gemini/config/plugins/cmdcatch",
      hookBinaryPath: mockHookInstalled
        ? "/Applications/CmdCatch.app/Contents/MacOS/cmdcatch-hook"
        : null,
      message: mockHookInstalled
        ? "Antigravity Hook 插件运行中"
        : "尚未安装 Antigravity Hook 插件",
    };
  }
  return invoke<HookInstallStatus>("get_hook_status");
}

export async function installAntigravityHook(): Promise<HookInstallStatus> {
  if (!isTauriEnv()) {
    mockHookInstalled = true;
    return getHookStatus();
  }
  return invoke<HookInstallStatus>("install_antigravity_hook");
}

export async function uninstallAntigravityHook(): Promise<HookInstallStatus> {
  if (!isTauriEnv()) {
    mockHookInstalled = false;
    return getHookStatus();
  }
  return invoke<HookInstallStatus>("uninstall_antigravity_hook");
}

export async function hideWindow(): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke("hide_window");
}

export async function onDataChanged(cb: () => void): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen("cmdcatch://data-changed", () => cb());
}

export async function onWindowOpened(
  cb: (openSettings: boolean) => void
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<boolean>("cmdcatch://window-opened", (e) => cb(Boolean(e.payload)));
}
