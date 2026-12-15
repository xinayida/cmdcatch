import { AlertTriangle, Check, Copy, FolderInput, Pencil, Pin, Trash2 } from "lucide-react";
import type { CommandRecord, ExecutionMode } from "../types";

interface CommandListProps {
  commands: CommandRecord[];
  selectedIndex: number;
  showProjectBadge: boolean;
  selectionMode: boolean;
  checkedIds: Set<string>;
  onHoverSelect: (index: number) => void;
  onToggleCheck: (commandId: string, shiftKey: boolean) => void;
  onLaunch: (cmd: CommandRecord, mode: ExecutionMode) => void;
  onTogglePin: (cmd: CommandRecord) => void;
  onEdit: (cmd: CommandRecord) => void;
  onMove: (cmd: CommandRecord) => void;
  onCopy: (cmd: CommandRecord) => void;
  onDelete: (cmd: CommandRecord) => void;
}

export function CommandList({
  commands,
  selectedIndex,
  showProjectBadge,
  selectionMode,
  checkedIds,
  onHoverSelect,
  onToggleCheck,
  onLaunch,
  onTogglePin,
  onEdit,
  onMove,
  onCopy,
  onDelete,
}: CommandListProps) {
  if (commands.length === 0) {
    return (
      <div className="empty-state">
        <div>暂无匹配的命令行指令</div>
        <small>
          可点击右上角「录入指令」手动添加，或在开启自动抓取后由 Antigravity 对话提取
        </small>
      </div>
    );
  }

  const showCheckboxes = selectionMode || checkedIds.size > 0;

  return (
    <div className={`command-list ${showCheckboxes ? "show-checkboxes" : ""}`}>
      {commands.map((cmd, idx) => {
        const firstLine = cmd.command.split("\n")[0] ?? cmd.command;
        const isMultiline = cmd.command.includes("\n");
        const isSelected = idx === selectedIndex;
        const isChecked = checkedIds.has(cmd.id);

        return (
          <div
            key={cmd.id}
            className={`command-row ${isSelected ? "selected" : ""} ${isChecked ? "checked" : ""}`}
            onMouseEnter={() => onHoverSelect(idx)}
            onClick={(e) => {
              if (selectionMode) {
                onToggleCheck(cmd.id, e.shiftKey);
                return;
              }
              const mode: ExecutionMode = e.metaKey || e.ctrlKey ? "execute" : "prefill";
              onLaunch(cmd, mode);
            }}
          >
            <button
              type="button"
              className={`row-check ${isChecked ? "checked" : ""}`}
              title={isChecked ? "取消选择" : "多选（支持 Shift 连选）"}
              onClick={(e) => {
                e.stopPropagation();
                onToggleCheck(cmd.id, e.shiftKey);
              }}
            >
              {isChecked && <Check size={11} strokeWidth={3} />}
            </button>

            <div className="command-row-main">
              <div className="command-row-top">
                {cmd.pinned && <Pin size={12} color="#38bdf8" />}
                <span className="command-code">
                  {firstLine}
                  {isMultiline ? " ↵" : ""}
                </span>
                {showProjectBadge && <span className="pill">{cmd.projectName}</span>}
                {cmd.sourceAgent === "manual" && <span className="pill manual">手动</span>}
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
                title="移动到项目"
                onClick={() => onMove(cmd)}
              >
                <FolderInput size={13} />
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
