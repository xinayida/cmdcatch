import { useState } from "react";
import { Check, Folder, Inbox, Plus } from "lucide-react";
import type { Project } from "../types";

interface MoveCommandsModalProps {
  commandCount: number;
  projects: Project[];
  currentSingleProjectId: string | null;
  onCancel: () => void;
  onConfirm: (targetProject: Project) => Promise<void>;
  onRequestCreateProject: () => void;
}

export function MoveCommandsModal({
  commandCount,
  projects,
  currentSingleProjectId,
  onCancel,
  onConfirm,
  onRequestCreateProject,
}: MoveCommandsModalProps) {
  const defaultTarget =
    projects.find((p) => p.id !== currentSingleProjectId)?.id ??
    projects[0]?.id ??
    "";
  const [targetId, setTargetId] = useState(defaultTarget);
  const [moving, setMoving] = useState(false);
  const [error, setError] = useState("");

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const target = projects.find((p) => p.id === targetId);
    if (!target) {
      setError("请选择目标项目");
      return;
    }
    setError("");
    setMoving(true);
    try {
      await onConfirm(target);
    } catch (err) {
      setError(String(err));
    } finally {
      setMoving(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onCancel}>
      <form
        className="modal-card"
        onClick={(e) => e.stopPropagation()}
        onSubmit={handleSubmit}
      >
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <h3 style={{ margin: 0, fontSize: 14 }}>
            移动 {commandCount} 条指令到项目
          </h3>
          <button
            type="button"
            className="icon-btn"
            onClick={onRequestCreateProject}
            title="先创建一个新项目"
          >
            <Plus size={13} />
            <span>新建项目</span>
          </button>
        </div>

        <div className="project-pick-list">
          {projects.map((proj) => {
            const isUncategorized = proj.id === "uncategorized";
            const isSameSource = proj.id === currentSingleProjectId;
            const isSelected = proj.id === targetId;

            return (
              <button
                key={proj.id}
                type="button"
                disabled={isSameSource}
                className={`project-pick-item ${isSelected ? "selected" : ""}`}
                onClick={() => setTargetId(proj.id)}
              >
                <span className="project-pick-main">
                  {isUncategorized ? <Inbox size={14} /> : <Folder size={14} />}
                  <span className="project-pick-text">
                    <span className="project-pick-name">
                      {proj.name}
                      {isSameSource ? "（当前所在项目）" : ""}
                    </span>
                    <span className="project-pick-path">
                      {proj.rootPath ?? "无归属工程目录"}
                    </span>
                  </span>
                </span>
                <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                  <span className="count-badge">{proj.commandCount}</span>
                  {isSelected && !isSameSource && <Check size={14} color="var(--accent)" />}
                </span>
              </button>
            );
          })}
        </div>

        {error && <div className="form-error">{error}</div>}

        <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
          <button type="button" className="btn-secondary" onClick={onCancel}>
            取消
          </button>
          <button
            type="submit"
            className="btn-primary"
            disabled={moving || !targetId || targetId === currentSingleProjectId}
          >
            {moving ? "移动中..." : "确认移动"}
          </button>
        </div>
      </form>
    </div>
  );
}
