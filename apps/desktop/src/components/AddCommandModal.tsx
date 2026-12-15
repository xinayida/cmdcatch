import { useState } from "react";
import { Plus, Terminal } from "lucide-react";
import type { Project } from "../types";

export interface AddCommandDraft {
  projectId: string;
  command: string;
  summary: string;
  pinned: boolean;
}

interface AddCommandModalProps {
  projects: Project[];
  initialDraft: AddCommandDraft;
  onCancel: () => void;
  onRequestCreateProject: (draft: AddCommandDraft) => void;
  onSave: (draft: AddCommandDraft) => Promise<void>;
}

export function AddCommandModal({
  projects,
  initialDraft,
  onCancel,
  onRequestCreateProject,
  onSave,
}: AddCommandModalProps) {
  const [projectId, setProjectId] = useState(
    initialDraft.projectId || projects[0]?.id || "uncategorized"
  );
  const [command, setCommand] = useState(initialDraft.command);
  const [summary, setSummary] = useState(initialDraft.summary);
  const [pinned, setPinned] = useState(initialDraft.pinned);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  const submitDraft = async () => {
    if (!command.trim()) {
      setError("请输入命令行内容");
      return;
    }
    setError("");
    setSaving(true);
    try {
      await onSave({
        projectId,
        command,
        summary,
        pinned,
      });
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    await submitDraft();
  };

  return (
    <div className="modal-backdrop" onClick={onCancel}>
      <form
        className="modal-card"
        onClick={(e) => e.stopPropagation()}
        onSubmit={handleSubmit}
      >
        <div className="modal-title-row">
          <span style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
            <Terminal size={15} color="var(--accent)" />
            <h3 style={{ margin: 0, fontSize: 14 }}>手动录入指令</h3>
          </span>
        </div>

        <div className="field-label">
          <div className="modal-field-header">
            <span>所属项目</span>
            <button
              type="button"
              className="icon-btn"
              style={{ height: 22, padding: "0 6px", fontSize: 11.5 }}
              onClick={() =>
                onRequestCreateProject({ projectId, command, summary, pinned })
              }
            >
              <Plus size={12} />
              <span>新建项目</span>
            </button>
          </div>
          <select
            className="select-input"
            value={projectId}
            onChange={(e) => setProjectId(e.target.value)}
          >
            {projects.map((proj) => (
              <option key={proj.id} value={proj.id}>
                {proj.name}
                {proj.rootPath ? ` (${proj.rootPath})` : "（无归属工程目录）"}
              </option>
            ))}
          </select>
        </div>

        <label className="field-label">
          <span>命令行内容 *</span>
          <textarea
            autoFocus
            className="textarea-input"
            rows={4}
            value={command}
            onChange={(e) => {
              setCommand(e.target.value);
              if (error) setError("");
            }}
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                e.preventDefault();
                void submitDraft();
              }
            }}
            placeholder="例如：pnpm --dir apps/desktop tauri dev"
          />
          <small>支持多行脚本，按 ⌘↵ 快速保存</small>
        </label>

        <label className="field-label">
          <span>备注 / 摘要（可选）</span>
          <input
            className="text-input"
            value={summary}
            onChange={(e) => setSummary(e.target.value)}
            placeholder="例如：启动桌面端开发模式"
          />
        </label>

        <label className="checkbox-inline">
          <input
            type="checkbox"
            checked={pinned}
            onChange={(e) => setPinned(e.target.checked)}
          />
          <span>保存后置顶收藏</span>
        </label>

        {error && <div className="form-error">{error}</div>}

        <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
          <button type="button" className="btn-secondary" onClick={onCancel}>
            取消
          </button>
          <button type="submit" className="btn-primary" disabled={saving}>
            {saving ? "保存中..." : "保存指令"}
          </button>
        </div>
      </form>
    </div>
  );
}
