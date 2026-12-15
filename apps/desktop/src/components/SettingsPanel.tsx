import { useEffect, useState } from "react";
import { CheckCircle2, Plug, XCircle } from "lucide-react";
import type { AppSettings, HookInstallStatus, TerminalKind } from "../types";

interface SettingsPanelProps {
  settings: AppSettings;
  hookStatus: HookInstallStatus | null;
  onSaveSettings: (next: AppSettings) => Promise<void>;
  onInstallHook: () => Promise<void>;
  onUninstallHook: () => Promise<void>;
  onClose: () => void;
}

export function SettingsPanel({
  settings,
  hookStatus,
  onSaveSettings,
  onInstallHook,
  onUninstallHook,
  onClose,
}: SettingsPanelProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  const handleSave = async () => {
    setBusy(true);
    try {
      await onSaveSettings(draft);
      onClose();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="settings-view">
      <div className="settings-card">
        <h3>Agent Hook 插件与自动抓取</h3>
        <div className="field-row">
          <div className="field-label">
            <span>开启自动抓取指令</span>
            <small>
              开启后，AI 回复中的命令行会先弹窗提示，经您确认后再保存到指令库
            </small>
          </div>
          <label className="switch-control">
            <input
              type="checkbox"
              checked={draft.autoCaptureEnabled}
              onChange={(e) =>
                setDraft({ ...draft, autoCaptureEnabled: e.target.checked })
              }
            />
            <span className="switch-slider" />
          </label>
        </div>

        <div className="field-row">
          <div className="field-label">
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
              {hookStatus?.installed ? (
                <CheckCircle2 size={14} color="#34d399" />
              ) : (
                <XCircle size={14} color="#94a3b8" />
              )}
              <strong>Antigravity（第一期已支持）</strong>
            </span>
            <small>
              {hookStatus?.message ?? "正在检查状态..."} · 插件目录：
              {hookStatus?.pluginDir ?? "~/.gemini/config/plugins/cmdcatch"}
            </small>
          </div>
          <div>
            {hookStatus?.installed ? (
              <button
                type="button"
                className="btn-secondary"
                onClick={onUninstallHook}
              >
                卸载 Hook
              </button>
            ) : (
              <button
                type="button"
                className="btn-primary"
                onClick={onInstallHook}
              >
                <Plug size={12} style={{ verticalAlign: "-1px", marginRight: 4 }} />
                一键安装 Hook
              </button>
            )}
          </div>
        </div>
        <div style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
          二期规划：Claude Code、Cursor、Gemini CLI 适配器与 Windows 终端支持。
        </div>
      </div>

      <div className="settings-card">
        <h3>呼出与终端配置（macOS）</h3>

        <div className="field-row">
          <div className="field-label">
            <span>全局呼出快捷键</span>
            <small>例如 Control+Command+K 或 Alt+Space</small>
          </div>
          <input
            className="text-input"
            style={{ width: 230 }}
            value={draft.hotkey}
            onChange={(e) => setDraft({ ...draft, hotkey: e.target.value })}
          />
        </div>

        <div className="field-row">
          <div className="field-label">
            <span>目标终端</span>
            <small>自动检测优先使用 iTerm2，否则回退到系统 Terminal.app</small>
          </div>
          <select
            className="select-input"
            value={draft.terminalKind}
            onChange={(e) =>
              setDraft({ ...draft, terminalKind: e.target.value as TerminalKind })
            }
          >
            <option value="auto">自动检测（iTerm2 优先）</option>
            <option value="terminal_app">macOS Terminal.app</option>
            <option value="iterm2">iTerm2</option>
            <option value="custom">自定义终端命令模板</option>
          </select>
        </div>

        {draft.terminalKind === "custom" && (
          <div className="field-label">
            <span>自定义启动命令模板（支持 {"{dir}"} / {"{command}"} / {"{shell_command}"}）</span>
            <input
              className="text-input"
              value={draft.customTerminalTemplate}
              onChange={(e) =>
                setDraft({ ...draft, customTerminalTemplate: e.target.value })
              }
              placeholder="例如：open -a Warp {dir}"
            />
          </div>
        )}

        <div className="field-row">
          <div className="field-label">
            <span>iTerm2 在新标签页打开</span>
            <small>关闭时每次打开新窗口</small>
          </div>
          <input
            type="checkbox"
            checked={draft.openInNewTab}
            onChange={(e) =>
              setDraft({ ...draft, openInNewTab: e.target.checked })
            }
          />
        </div>
      </div>

      <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
        <button type="button" className="btn-secondary" onClick={onClose}>
          返回面板
        </button>
        <button
          type="button"
          className="btn-primary"
          disabled={busy}
          onClick={handleSave}
        >
          {busy ? "保存中..." : "保存设置"}
        </button>
      </div>
    </div>
  );
}
