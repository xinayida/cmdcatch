import { AlertTriangle, Copy, Pencil, Pin, Trash2 } from "lucide-react";
import type { CommandRecord, ExecutionMode } from "../types";

interface CommandListProps {
  commands: CommandRecord[];
  selectedIndex: number;
  showProjectBadge: boolean;
  onHoverSelect: (index: number) => void;
  onLaunch: (cmd: CommandRecord, mode: ExecutionMode) => void;
  onTogglePin: (cmd: CommandRecord) => void;
  onEdit: (cmd: CommandRecord) => void;
  onCopy: (cmd: CommandRecord) => void;
  onDelete: (cmd: CommandRecord) => void;
}

export function CommandList({
  commands,
  selectedIndex,
  showProjectBadge,
  onHoverSelect,
  onLaunch,
  onTogglePin,
  onEdit,
  onCopy,
  onDelete,
}: CommandListProps) {
  if (commands.length === 0) {
    return (
      <div className="empty-state">
        <div>暂无匹配的命令行指令</div>
        <small>在 Antigravity 对话中让 AI 输出 bash/zsh 代码块后将自动收集到这里</small>
      </div>
    );
  }

  return (
    <div className="command-list">
      {commands.map((cmd, idx) => {
        const firstLine = cmd.command.split("\n")[0] ?? cmd.command;
        const isMultiline = cmd.command.includes("\n");
        const isSelected = idx === selectedIndex;

        return (
          <div
            key={cmd.id}
            className={`command-row ${isSelected ? "selected" : ""}`}
            onMouseEnter={() => onHoverSelect(idx)}
            onClick={(e) => {
              const mode: ExecutionMode = e.metaKey || e.ctrlKey ? "execute" : "prefill";
              onLaunch(cmd, mode);
            }}
          >
            <div className="command-row-main">
              <div className="command-row-top">
                {cmd.pinned && <Pin size={12} color="#38bdf8" />}
                <span className="command-code">
                  {firstLine}
                  {isMultiline ? " ↵" : ""}
                </span>
                {showProjectBadge && <span className="pill">{cmd.projectName}</span>}
                {cmd.safetyWarning && (
                  <span
                    className={`pill ${cmd.safetyWarning.hasHighRisk ? "danger" : "warn"}`}
                    title={cmd.safetyWarning.reasons.join("；")}
                  >
                    <AlertTriangle size={10} style={{ verticalAlign: "-1px", marginRight: 3 }} />
                    {cmd.safetyWarning.hasHighRisk ? "高危" : "占位符"}
                  </span>
                )}
              </div>
              {cmd.summary && <div className="command-summary">{cmd.summary}</div>}
            </div>

            <div className="row-actions" onClick={(e) => e.stopPropagation()}>
              <button
                type="button"
                className={`icon-btn ${cmd.pinned ? "active" : ""}`}
                title={cmd.pinned ? "取消置顶" : "置顶收藏"}
                onClick={() => onTogglePin(cmd)}
              >
                <Pin size={13} />
              </button>
              <button
                type="button"
                className="icon-btn"
                title="编辑命令或备注"
                onClick={() => onEdit(cmd)}
              >
                <Pencil size={13} />
              </button>
              <button
                type="button"
                className="icon-btn"
                title="复制命令 (⌘C)"
                onClick={() => onCopy(cmd)}
              >
                <Copy size={13} />
              </button>
              <button
                type="button"
                className="icon-btn danger"
                title="删除"
                onClick={() => onDelete(cmd)}
              >
                <Trash2 size={13} />
              </button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
