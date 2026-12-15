import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  CheckSquare,
  FolderInput,
  Plus,
  Radio,
  Search,
  Settings,
  Sparkles,
} from "lucide-react";
import * as api from "./api";
import { AddCommandModal, type AddCommandDraft } from "./components/AddCommandModal";
import { CommandList } from "./components/CommandList";
import { CommandPreview } from "./components/CommandPreview";
import { CreateProjectModal } from "./components/CreateProjectModal";
import { EditCommandModal } from "./components/EditCommandModal";
import { MoveCommandsModal } from "./components/MoveCommandsModal";
import { PendingCaptureModal } from "./components/PendingCaptureModal";
import { ProjectSidebar } from "./components/ProjectSidebar";
import { SettingsPanel } from "./components/SettingsPanel";
import type {
  AppSettings,
  CommandRecord,
  ExecutionMode,
  HookInstallStatus,
  PendingCapture,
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
  const [showCreateProject, setShowCreateProject] = useState(false);
  const [selectionMode, setSelectionMode] = useState(false);
  const [checkedIds, setCheckedIds] = useState<Set<string>>(() => new Set());
  const [movingIds, setMovingIds] = useState<string[] | null>(null);
  const [pendingMoveIds, setPendingMoveIds] = useState<string[] | null>(null);
  const [showAddCommand, setShowAddCommand] = useState(false);
  const [manualDraft, setManualDraft] = useState<AddCommandDraft | null>(null);
  const [pendingManualDraft, setPendingManualDraft] = useState<AddCommandDraft | null>(null);
  const [pendingCaptures, setPendingCaptures] = useState<PendingCapture[]>([]);
  const [showPendingModal, setShowPendingModal] = useState(false);
  const [toast, setToast] = useState<string>("");

  const searchInputRef = useRef<HTMLInputElement>(null);
  const lastCheckedIdRef = useRef<string | null>(null);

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
    setCheckedIds((prev) => {
      if (prev.size === 0) return prev;
      const validIds = new Set(cmds.map((c) => c.id));
      const next = new Set<string>();
      for (const id of prev) {
        if (validIds.has(id)) next.add(id);
      }
      return next.size === prev.size ? prev : next;
    });
  }, [selectedProjectId, query]);

  const refreshMeta = useCallback(async () => {
    const [cfg, status] = await Promise.all([
      api.getSettings(),
      api.getHookStatus(),
    ]);
    setSettings(cfg);
    setHookStatus(status);
  }, []);

  const refreshPendingCaptures = useCallback(async (forceOpenModal: boolean) => {
    const list = await api.listPendingCaptures();
    setPendingCaptures(list);
    if (list.length === 0) {
      setShowPendingModal(false);
      return;
    }
    const hasUnprompted = list.some((p) => !p.prompted);
    if (forceOpenModal || hasUnprompted) {
      setShowPendingModal(true);
      if (hasUnprompted) {
        await api.markPendingCapturesPrompted();
      }
    }
  }, []);

  useEffect(() => {
    void refreshData();
  }, [refreshData]);

  useEffect(() => {
    void refreshMeta();
    void refreshPendingCaptures(false);
  }, [refreshMeta, refreshPendingCaptures]);

  const openManualAdd = useCallback(() => {
    const defaultProjectId =
      selectedProjectId !== "all"
        ? selectedProjectId
        : (projects.find((p) => p.id === "uncategorized")?.id ??
            projects[0]?.id ??
            "uncategorized");
    setManualDraft({
      projectId: defaultProjectId,
      command: "",
      summary: "",
      pinned: false,
    });
    setShowSettings(false);
    setShowAddCommand(true);
  }, [projects, selectedProjectId]);

  useEffect(() => {
    let unlistenData: (() => void) | undefined;
    let unlistenOpen: (() => void) | undefined;
    let unlistenPending: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;
    let unlistenManualAdd: (() => void) | undefined;

    void api.onDataChanged(() => {
      void refreshData();
      void refreshPendingCaptures(false);
    }).then((fn) => {
      unlistenData = fn;
    });

    void api.onWindowOpened((openSettings) => {
      setShowSettings(openSettings);
      void refreshData();
      void refreshMeta();
      void refreshPendingCaptures(false);
      if (!openSettings) {
        window.setTimeout(() => searchInputRef.current?.focus(), 30);
      }
    }).then((fn) => {
      unlistenOpen = fn;
    });

    void api.onPendingCaptures(() => {
      void refreshPendingCaptures(true);
    }).then((fn) => {
      unlistenPending = fn;
    });

    void api.onSettingsChanged((next) => {
      setSettings(next);
    }).then((fn) => {
      unlistenSettings = fn;
    });

    void api.onOpenManualAdd(() => {
      openManualAdd();
    }).then((fn) => {
      unlistenManualAdd = fn;
    });

    return () => {
      unlistenData?.();
      unlistenOpen?.();
      unlistenPending?.();
      unlistenSettings?.();
      unlistenManualAdd?.();
    };
  }, [openManualAdd, refreshData, refreshMeta, refreshPendingCaptures]);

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

  const handleToggleAutoCapture = useCallback(async () => {
    if (!settings) return;
    const next: AppSettings = {
      ...settings,
      autoCaptureEnabled: !settings.autoCaptureEnabled,
    };
    try {
      await api.saveSettings(next);
      setSettings(next);
      showToast(
        next.autoCaptureEnabled
          ? "已开启自动抓取指令（抓取后将弹窗确认）"
          : "已关闭自动抓取指令"
      );
    } catch (err) {
      showToast(`切换自动抓取失败：${String(err)}`);
    }
  }, [settings, showToast]);

  const handleToggleCheck = useCallback(
    (commandId: string, shiftKey: boolean) => {
      setCheckedIds((prev) => {
        const next = new Set(prev);
        if (shiftKey && lastCheckedIdRef.current) {
          const anchorIdx = commands.findIndex((c) => c.id === lastCheckedIdRef.current);
          const targetIdx = commands.findIndex((c) => c.id === commandId);
          if (anchorIdx !== -1 && targetIdx !== -1) {
            const [start, end] =
              anchorIdx <= targetIdx ? [anchorIdx, targetIdx] : [targetIdx, anchorIdx];
            for (let idx = start; idx <= end; idx += 1) {
              next.add(commands[idx].id);
            }
            return next;
          }
        }
        if (next.has(commandId)) {
          next.delete(commandId);
        } else {
          next.add(commandId);
        }
        return next;
      });
      lastCheckedIdRef.current = commandId;
    },
    [commands]
  );

  const clearSelection = useCallback(() => {
    setCheckedIds(new Set());
    setSelectionMode(false);
    lastCheckedIdRef.current = null;
  }, []);

  // Global keyboard navigation inside the floating palette
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (editing || showCreateProject || movingIds || showAddCommand || showPendingModal) {
        if (e.key === "Escape") {
          setEditing(null);
          setShowCreateProject(false);
          setMovingIds(null);
          setPendingMoveIds(null);
          setShowAddCommand(false);
          setPendingManualDraft(null);
          setShowPendingModal(false);
        }
        return;
      }
      if (e.key === "Escape") {
        if (selectionMode || checkedIds.size > 0) {
          clearSelection();
        } else if (showSettings) {
          setShowSettings(false);
        } else {
          void api.hideWindow();
        }
        return;
      }
      if (showSettings) return;

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "n") {
        e.preventDefault();
        openManualAdd();
      } else if (e.key === "ArrowDown") {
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
  }, [
    checkedIds.size,
    clearSelection,
    commands,
    editing,
    handleCopy,
    handleLaunch,
    movingIds,
    openManualAdd,
    selectedIndex,
    selectionMode,
    showAddCommand,
    showCreateProject,
    showPendingModal,
    showSettings,
  ]);

  const activeCommand = commands[selectedIndex] ?? null;

  const currentSingleProjectId = useMemo(() => {
    if (!movingIds || movingIds.length === 0) return null;
    const idSet = new Set(movingIds);
    const projectIds = new Set(
      commands.filter((c) => idSet.has(c.id)).map((c) => c.projectId)
    );
    return projectIds.size === 1 ? Array.from(projectIds)[0] : null;
  }, [commands, movingIds]);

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
              placeholder="搜索命令行指令、备注或项目名…"
            />
            {settings && (
              <button
                type="button"
                className={`capture-switch-btn ${settings.autoCaptureEnabled ? "on" : "off"}`}
                title={
                  settings.autoCaptureEnabled
                    ? "自动抓取已开启（点击关闭）"
                    : "自动抓取已关闭（点击开启）"
                }
                onClick={handleToggleAutoCapture}
              >
                <Radio size={12} />
                <span>
                  {settings.autoCaptureEnabled ? "自动抓取: 开" : "自动抓取: 关"}
                </span>
              </button>
            )}
            <button
              type="button"
              className="icon-btn"
              title="手动录入指令 (⌘N)"
              onClick={openManualAdd}
            >
              <Plus size={14} />
              <span>录入</span>
            </button>
            <button
              type="button"
              className={`icon-btn ${selectionMode || checkedIds.size > 0 ? "active" : ""}`}
              title="多选并批量移动指令"
              onClick={() => {
                if (selectionMode || checkedIds.size > 0) {
                  clearSelection();
                } else {
                  setSelectionMode(true);
                }
              }}
            >
              <CheckSquare size={14} />
              <span>多选</span>
            </button>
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

      {!showSettings && pendingCaptures.length > 0 && !showPendingModal && (
        <div className="pending-banner">
          <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <Sparkles size={13} />
            <span>
              有 <strong>{pendingCaptures.length}</strong> 条自动抓取的指令待您确认保存
            </span>
          </span>
          <div style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <button
              type="button"
              className="btn-secondary batch-btn"
              onClick={async () => {
                await api.discardPendingCaptures(pendingCaptures.map((p) => p.id));
                setPendingCaptures([]);
                showToast("已忽略待确认指令");
              }}
            >
              全部忽略
            </button>
            <button
              type="button"
              className="btn-primary batch-btn"
              onClick={() => setShowPendingModal(true)}
            >
              查看并确认
            </button>
          </div>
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
              clearSelection();
            }}
            onCreateProject={() => {
              setPendingMoveIds(null);
              setShowCreateProject(true);
            }}
          />

          <section className="command-column">
            {(selectionMode || checkedIds.size > 0) && (
              <div className="batch-bar">
                <span className="batch-info">
                  已选 <strong>{checkedIds.size}</strong> / {commands.length} 条
                </span>
                <div className="batch-actions">
                  <button
                    type="button"
                    className="btn-secondary batch-btn"
                    disabled={commands.length === 0}
                    onClick={() => {
                      if (checkedIds.size === commands.length) {
                        setCheckedIds(new Set());
                      } else {
                        setCheckedIds(new Set(commands.map((c) => c.id)));
                      }
                    }}
                  >
                    {commands.length > 0 && checkedIds.size === commands.length
                      ? "取消全选"
                      : "全选当前"}
                  </button>
                  <button
                    type="button"
                    className="btn-primary batch-btn"
                    disabled={checkedIds.size === 0}
                    onClick={() => setMovingIds(Array.from(checkedIds))}
                    style={{ display: "inline-flex", alignItems: "center", gap: 4 }}
                  >
                    <FolderInput size={12} />
                    <span>移动到项目…</span>
                  </button>
                  <button
                    type="button"
                    className="btn-secondary batch-btn"
                    onClick={clearSelection}
                  >
                    完成
                  </button>
                </div>
              </div>
            )}

            <CommandList
              commands={commands}
              selectedIndex={selectedIndex}
              showProjectBadge={selectedProjectId === "all"}
              selectionMode={selectionMode}
              checkedIds={checkedIds}
              onHoverSelect={setSelectedIndex}
              onToggleCheck={handleToggleCheck}
              onLaunch={handleLaunch}
              onTogglePin={handleTogglePin}
              onEdit={setEditing}
              onMove={(cmd) => setMovingIds([cmd.id])}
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
            <kbd>⌘N</kbd>录入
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

      {showCreateProject && (
        <CreateProjectModal
          onCancel={() => {
            setShowCreateProject(false);
            if (pendingMoveIds) {
              setMovingIds(pendingMoveIds);
              setPendingMoveIds(null);
            } else if (pendingManualDraft) {
              setManualDraft(pendingManualDraft);
              setPendingManualDraft(null);
              setShowAddCommand(true);
            }
          }}
          onCreated={async (project) => {
            setShowCreateProject(false);
            await refreshData();
            showToast(`已创建项目「${project.name}」`);
            if (pendingMoveIds) {
              setMovingIds(pendingMoveIds);
              setPendingMoveIds(null);
            } else if (pendingManualDraft) {
              setManualDraft({ ...pendingManualDraft, projectId: project.id });
              setPendingManualDraft(null);
              setShowAddCommand(true);
            } else {
              setSelectedProjectId(project.id);
              setSelectedIndex(0);
            }
          }}
        />
      )}

      {showAddCommand && manualDraft && (
        <AddCommandModal
          projects={projects}
          initialDraft={manualDraft}
          onCancel={() => {
            setShowAddCommand(false);
            setManualDraft(null);
          }}
          onRequestCreateProject={(draft) => {
            setPendingManualDraft(draft);
            setShowAddCommand(false);
            setShowCreateProject(true);
          }}
          onSave={async (draft) => {
            const saved = await api.addManualCommand(
              draft.projectId,
              draft.command,
              draft.summary,
              draft.pinned
            );
            setShowAddCommand(false);
            setManualDraft(null);
            if (selectedProjectId !== "all" && selectedProjectId !== saved.projectId) {
              setSelectedProjectId(saved.projectId);
            }
            await refreshData();
            showToast(`已录入指令到「${saved.projectName}」`);
          }}
        />
      )}

      {showPendingModal && pendingCaptures.length > 0 && (
        <PendingCaptureModal
          captures={pendingCaptures}
          projects={projects}
          onPostpone={() => setShowPendingModal(false)}
          onDiscardAll={async (ids) => {
            await api.discardPendingCaptures(ids);
            setShowPendingModal(false);
            await refreshPendingCaptures(false);
            showToast("已忽略自动抓取的指令");
          }}
          onConfirm={async (items, clearIds) => {
            const saved = await api.confirmPendingCaptures(items, clearIds);
            setShowPendingModal(false);
            await Promise.all([refreshData(), refreshPendingCaptures(false)]);
            showToast(`已确认保存 ${saved.length} 条指令`);
          }}
        />
      )}

      {movingIds && (
        <MoveCommandsModal
          commandCount={movingIds.length}
          projects={projects}
          currentSingleProjectId={currentSingleProjectId}
          onCancel={() => setMovingIds(null)}
          onRequestCreateProject={() => {
            setPendingMoveIds(movingIds);
            setMovingIds(null);
            setShowCreateProject(true);
          }}
          onConfirm={async (targetProject) => {
            const count = await api.moveCommands(movingIds, targetProject.id);
            setMovingIds(null);
            clearSelection();
            await refreshData();
            showToast(`已将 ${count} 条指令移动到「${targetProject.name}」`);
          }}
        />
      )}
    </div>
  );
}
