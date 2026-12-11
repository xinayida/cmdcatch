import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, Search, Settings } from "lucide-react";
import * as api from "./api";
import { CommandList } from "./components/CommandList";
import { CommandPreview } from "./components/CommandPreview";
import { EditCommandModal } from "./components/EditCommandModal";
import { ProjectSidebar } from "./components/ProjectSidebar";
import { SettingsPanel } from "./components/SettingsPanel";
import type {
  AppSettings,
  CommandRecord,
  ExecutionMode,
  HookInstallStatus,
  Project,
} from "./types";

export default function App() {
  const [projects, setProjects] = useState<Project[]>([]);
  const [selectedProjectId, setSelectedProjectId] = useState<string>("all");
  const [query, setQuery] = useState("");
  const [commands, setCommands] = useState<CommandRecord[]>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [showSettings, setShowSettings] = useState(false);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [hookStatus, setHookStatus] = useState<HookInstallStatus | null>(null);
  const [editing, setEditing] = useState<CommandRecord | null>(null);
  const [toast, setToast] = useState<string>("");

  const searchInputRef = useRef<HTMLInputElement>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((prev) => (prev === msg ? "" : prev));
    }, 2600);
  }, []);

  const refreshData = useCallback(async () => {
    const [projs, cmds] = await Promise.all([
      api.listProjects(),
      api.listCommands(selectedProjectId, query),
    ]);
    setProjects(projs);
    setCommands(cmds);
    setSelectedIndex((idx) => (cmds.length === 0 ? 0 : Math.min(idx, cmds.length - 1)));
  }, [selectedProjectId, query]);

  const refreshMeta = useCallback(async () => {
    const [cfg, status] = await Promise.all([
      api.getSettings(),
      api.getHookStatus(),
    ]);
    setSettings(cfg);
    setHookStatus(status);
  }, []);

  useEffect(() => {
    void refreshData();
  }, [refreshData]);

  useEffect(() => {
    void refreshMeta();
  }, [refreshMeta]);

  useEffect(() => {
    let unlistenData: (() => void) | undefined;
    let unlistenOpen: (() => void) | undefined;

    void api.onDataChanged(() => {
      void refreshData();
    }).then((fn) => {
      unlistenData = fn;
    });

    void api.onWindowOpened((openSettings) => {
      setShowSettings(openSettings);
      void refreshData();
      void refreshMeta();
      if (!openSettings) {
        window.setTimeout(() => searchInputRef.current?.focus(), 30);
      }
    }).then((fn) => {
      unlistenOpen = fn;
    });

    return () => {
      unlistenData?.();
      unlistenOpen?.();
    };
  }, [refreshData, refreshMeta]);

  const handleLaunch = useCallback(
    async (cmd: CommandRecord, mode: ExecutionMode) => {
      try {
        const outcome = await api.launchCommand(cmd.id, mode);
        if (outcome.downgradedBySafety) {
          showToast("检测到高危命令或占位符，已自动降级为仅填充不回车");
        } else if (outcome.effectiveMode === "execute") {
          showToast(`已在 ${outcome.terminalUsed} 中执行`);
        } else {
          showToast(`已填充到 ${outcome.terminalUsed}`);
        }
        void refreshData();
      } catch (err) {
        showToast(`启动终端失败：${String(err)}`);
      }
    },
    [refreshData, showToast]
  );

  const handleCopy = useCallback(
    async (cmd: CommandRecord) => {
      try {
        await navigator.clipboard.writeText(cmd.command);
        showToast("已复制到剪贴板");
      } catch {
        showToast("复制失败");
      }
    },
    [showToast]
  );

  const handleTogglePin = useCallback(
    async (cmd: CommandRecord) => {
      await api.togglePin(cmd.id);
      await refreshData();
    },
    [refreshData]
  );

  const handleDelete = useCallback(
    async (cmd: CommandRecord) => {
      await api.deleteCommand(cmd.id);
      showToast("已删除指令");
      await refreshData();
    },
    [refreshData, showToast]
  );

  const handleInstallHook = useCallback(async () => {
    try {
      const status = await api.installAntigravityHook();
      setHookStatus(status);
      showToast(status.message);
    } catch (err) {
      showToast(`安装 Hook 失败：${String(err)}`);
    }
  }, [showToast]);

  const handleUninstallHook = useCallback(async () => {
    try {
      const status = await api.uninstallAntigravityHook();
      setHookStatus(status);
      showToast(status.message);
    } catch (err) {
      showToast(`卸载 Hook 失败：${String(err)}`);
    }
  }, [showToast]);

  // Global keyboard navigation inside the floating palette
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (editing) {
        if (e.key === "Escape") setEditing(null);
        return;
      }
      if (e.key === "Escape") {
        if (showSettings) {
          setShowSettings(false);
        } else {
          void api.hideWindow();
        }
        return;
      }
      if (showSettings) return;

      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((i) =>
          commands.length === 0 ? 0 : (i + 1) % commands.length
        );
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((i) =>
          commands.length === 0 ? 0 : (i - 1 + commands.length) % commands.length
        );
      } else if (e.key === "Enter" && commands[selectedIndex]) {
        e.preventDefault();
        const mode: ExecutionMode = e.metaKey || e.ctrlKey ? "execute" : "prefill";
        void handleLaunch(commands[selectedIndex], mode);
      } else if (
        (e.metaKey || e.ctrlKey) &&
        e.key.toLowerCase() === "c" &&
        window.getSelection()?.toString() === "" &&
        commands[selectedIndex]
      ) {
        e.preventDefault();
        void handleCopy(commands[selectedIndex]);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [commands, editing, handleCopy, handleLaunch, selectedIndex, showSettings]);

  const activeCommand = commands[selectedIndex] ?? null;

  return (
    <div className="palette-shell">
      <header className="search-bar">
        {showSettings ? (
          <>
            <button
              type="button"
              className="icon-btn"
              onClick={() => setShowSettings(false)}
            >
              <ArrowLeft size={15} />
              <span>返回</span>
            </button>
            <div style={{ flex: 1, fontWeight: 600, fontSize: 14 }}>
              CmdCatch 偏好设置
            </div>
          </>
        ) : (
          <>
            <Search size={16} className="search-icon" />
            <input
              ref={searchInputRef}
              autoFocus
              className="search-input"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setSelectedIndex(0);
              }}
              placeholder="搜索 AI 收集的命令行指令、备注或项目名…"
            />
            <button
              type="button"
              className="icon-btn"
              title="偏好设置与 Hook 管理"
              onClick={() => setShowSettings(true)}
            >
              <Settings size={15} />
            </button>
          </>
        )}
      </header>

      {!showSettings && hookStatus && !hookStatus.installed && (
        <div className="setup-banner">
          <span>尚未安装 Antigravity Hook 插件，安装后即可自动收集 AI 回复中的命令行指令。</span>
          <button
            type="button"
            className="btn-primary"
            onClick={handleInstallHook}
          >
            一键安装 Hook
          </button>
        </div>
      )}

      {showSettings && settings ? (
        <SettingsPanel
          settings={settings}
          hookStatus={hookStatus}
          onSaveSettings={async (next) => {
            await api.saveSettings(next);
            setSettings(next);
            showToast("设置已保存");
          }}
          onInstallHook={handleInstallHook}
          onUninstallHook={handleUninstallHook}
          onClose={() => setShowSettings(false)}
        />
      ) : (
        <div className="main-body">
          <ProjectSidebar
            projects={projects}
            selectedProjectId={selectedProjectId}
            onSelect={(pid) => {
              setSelectedProjectId(pid);
              setSelectedIndex(0);
            }}
          />

          <section className="command-column">
            <CommandList
              commands={commands}
              selectedIndex={selectedIndex}
              showProjectBadge={selectedProjectId === "all"}
              onHoverSelect={setSelectedIndex}
              onLaunch={handleLaunch}
              onTogglePin={handleTogglePin}
              onEdit={setEditing}
              onCopy={handleCopy}
              onDelete={handleDelete}
            />
            <CommandPreview command={activeCommand} />
          </section>
        </div>
      )}

      <footer className="footer-bar">
        <div className="hotkey-hints">
          <span>
            <kbd>↵</kbd>填充到终端
          </span>
          <span>
            <kbd>⌘↵</kbd>直接执行
          </span>
          <span>
            <kbd>⌘C</kbd>复制
          </span>
          <span>
            <kbd>Esc</kbd>隐藏
          </span>
        </div>
        {toast ? (
          <span className="toast-msg">{toast}</span>
        ) : (
          <span>CmdCatch · Antigravity Hook</span>
        )}
      </footer>

      {editing && (
        <EditCommandModal
          record={editing}
          onCancel={() => setEditing(null)}
          onSave={async (command, summary) => {
            await api.updateCommand(editing.id, command, summary);
            setEditing(null);
            showToast("已更新指令");
            await refreshData();
          }}
        />
      )}
    </div>
  );
}
