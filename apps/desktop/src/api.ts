import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  CommandRecord,
  ConfirmPendingItem,
  ExecutionMode,
  HookInstallStatus,
  LaunchOutcome,
  PendingCapture,
  Project,
} from "./types";

const isTauriEnv = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// Browser preview fallback data so `pnpm dev:web` works outside Tauri.
let mockSettings: AppSettings = {
  hotkey: "Control+Command+K",
  terminalKind: "auto",
  customTerminalTemplate: "",
  openInNewTab: false,
  maxTrayProjects: 6,
  maxTrayCommandsPerProject: 5,
  autoCaptureEnabled: true,
};

let mockPendingCaptures: PendingCapture[] = [];

let mockHookInstalled = false;

let mockProjects: Project[] = [
  {
    id: "proj_cmdcatch",
    name: "cmdcatch",
    rootPath: "/Users/wangwei/workspace/project/cmdcatch",
    commandCount: 2,
    lastActivityAt: new Date().toISOString(),
  },
  {
    id: "uncategorized",
    name: "未归类",
    rootPath: null,
    commandCount: 1,
    lastActivityAt: new Date().toISOString(),
  },
];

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
    const counts = new Map<string, number>();
    for (const cmd of mockCommands) {
      counts.set(cmd.projectId, (counts.get(cmd.projectId) ?? 0) + 1);
    }
    return mockProjects
      .map((p) => ({
        ...p,
        commandCount: counts.get(p.id) ?? 0,
      }))
      .sort((a, b) => {
        if (a.id === "uncategorized") return 1;
        if (b.id === "uncategorized") return -1;
        return b.lastActivityAt.localeCompare(a.lastActivityAt);
      });
  }
  return invoke<Project[]>("list_projects");
}

export async function createProject(
  name: string,
  rootPath: string | null
): Promise<Project> {
  if (!isTauriEnv()) {
    const cleanName = name.trim();
    if (!cleanName) throw new Error("项目名称不能为空");
    const cleanPath = rootPath?.trim() || null;
    if (cleanPath && mockProjects.some((p) => p.rootPath === cleanPath)) {
      throw new Error("该路径已存在对应项目");
    }
    const created: Project = {
      id: `proj_${Date.now()}`,
      name: cleanName,
      rootPath: cleanPath,
      commandCount: 0,
      lastActivityAt: new Date().toISOString(),
    };
    mockProjects = [created, ...mockProjects];
    return created;
  }
  return invoke<Project>("create_project", { name, rootPath });
}

export async function pickProjectDirectory(): Promise<string | null> {
  if (!isTauriEnv()) {
    return "/Users/dev/new-project";
  }
  return invoke<string | null>("pick_project_directory");
}

export async function moveCommands(
  commandIds: string[],
  targetProjectId: string
): Promise<number> {
  if (!isTauriEnv()) {
    const target = mockProjects.find((p) => p.id === targetProjectId);
    if (!target) throw new Error("目标项目不存在");
    const idSet = new Set(commandIds);
    let moved = 0;
    for (const cmd of mockCommands) {
      if (idSet.has(cmd.id) && cmd.projectId !== targetProjectId) {
        cmd.projectId = target.id;
        cmd.projectName = target.name;
        cmd.projectPath = target.rootPath;
        moved += 1;
      }
    }
    return moved;
  }
  return invoke<number>("move_commands", { commandIds, targetProjectId });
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

export async function addManualCommand(
  projectId: string,
  command: string,
  summary: string,
  pinned: boolean
): Promise<CommandRecord> {
  if (!isTauriEnv()) {
    const cleanCmd = command.trim();
    if (!cleanCmd) throw new Error("命令行内容不能为空");
    const target = mockProjects.find((p) => p.id === projectId);
    if (!target) throw new Error("目标项目不存在");
    const now = new Date().toISOString();
    const existing = mockCommands.find(
      (c) => c.projectId === target.id && c.command.trim() === cleanCmd
    );
    if (existing) {
      existing.seenCount += 1;
      existing.lastSeenAt = now;
      if (summary.trim()) existing.summary = summary.trim();
      if (pinned) existing.pinned = true;
      return existing;
    }
    const created: CommandRecord = {
      id: `manual_${Date.now()}`,
      projectId: target.id,
      projectName: target.name,
      projectPath: target.rootPath,
      command: cleanCmd,
      summary: summary.trim(),
      sourceAgent: "manual",
      conversationId: null,
      pinned,
      seenCount: 1,
      runCount: 0,
      createdAt: now,
      lastSeenAt: now,
      lastRunAt: null,
      safetyWarning: null,
    };
    mockCommands = [created, ...mockCommands];
    return created;
  }
  return invoke<CommandRecord>("add_manual_command", {
    projectId,
    command,
    summary,
    pinned,
  });
}

export async function listPendingCaptures(): Promise<PendingCapture[]> {
  if (!isTauriEnv()) return [...mockPendingCaptures];
  return invoke<PendingCapture[]>("list_pending_captures");
}

export async function markPendingCapturesPrompted(): Promise<void> {
  if (!isTauriEnv()) {
    mockPendingCaptures = mockPendingCaptures.map((p) => ({ ...p, prompted: true }));
    return;
  }
  return invoke("mark_pending_captures_prompted");
}

export async function confirmPendingCaptures(
  items: ConfirmPendingItem[],
  clearIds: string[]
): Promise<CommandRecord[]> {
  if (!isTauriEnv()) {
    const clearSet = new Set(clearIds);
    const saved: CommandRecord[] = [];
    const now = new Date().toISOString();
    for (const item of items) {
      clearSet.add(item.id);
      const pendingMeta = mockPendingCaptures.find((p) => p.id === item.id);
      let proj = mockProjects.find((p) => p.id === item.projectId);
      if (!proj && pendingMeta && pendingMeta.projectId === item.projectId) {
        proj = {
          id: pendingMeta.projectId,
          name: pendingMeta.projectName,
          rootPath: pendingMeta.projectPath,
          commandCount: 0,
          lastActivityAt: now,
        };
        mockProjects = [proj, ...mockProjects];
      }
      if (!proj) throw new Error("目标项目不存在");
      const rec: CommandRecord = {
        id: `cmd_${Date.now()}_${Math.random().toString(16).slice(2, 6)}`,
        projectId: proj.id,
        projectName: proj.name,
        projectPath: proj.rootPath,
        command: item.command.trim(),
        summary: item.summary.trim(),
        sourceAgent: pendingMeta?.sourceAgent ?? "antigravity",
        conversationId: pendingMeta?.conversationId ?? null,
        pinned: false,
        seenCount: 1,
        runCount: 0,
        createdAt: now,
        lastSeenAt: now,
        lastRunAt: null,
        safetyWarning: pendingMeta?.safetyWarning ?? null,
      };
      mockCommands = [rec, ...mockCommands];
      saved.push(rec);
    }
    mockPendingCaptures = mockPendingCaptures.filter((p) => !clearSet.has(p.id));
    return saved;
  }
  return invoke<CommandRecord[]>("confirm_pending_captures", { items, clearIds });
}

export async function discardPendingCaptures(ids: string[]): Promise<number> {
  if (!isTauriEnv()) {
    const idSet = new Set(ids);
    const before = mockPendingCaptures.length;
    mockPendingCaptures = mockPendingCaptures.filter((p) => !idSet.has(p.id));
    return before - mockPendingCaptures.length;
  }
  return invoke<number>("discard_pending_captures", { ids });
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

export async function onPendingCaptures(cb: () => void): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen("cmdcatch://pending-captures", () => cb());
}

export async function onSettingsChanged(
  cb: (settings: AppSettings) => void
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<AppSettings>("cmdcatch://settings-changed", (e) => cb(e.payload));
}

export async function onOpenManualAdd(cb: () => void): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen("cmdcatch://open-manual-add", () => cb());
}
