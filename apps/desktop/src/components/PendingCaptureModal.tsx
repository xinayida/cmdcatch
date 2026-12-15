import { useEffect, useMemo, useState } from "react";
import { AlertTriangle, Check, Sparkles } from "lucide-react";
import type { ConfirmPendingItem, PendingCapture, Project } from "../types";

interface PendingCaptureModalProps {
  captures: PendingCapture[];
  projects: Project[];
  onPostpone: () => void;
  onDiscardAll: (ids: string[]) => Promise<void>;
  onConfirm: (items: ConfirmPendingItem[], clearIds: string[]) => Promise<void>;
}

interface EditableCaptureDraft {
  id: string;
  checked: boolean;
  projectId: string;
  command: string;
  summary: string;
}

export function PendingCaptureModal({
  captures,
  projects,
  onPostpone,
  onDiscardAll,
  onConfirm,
}: PendingCaptureModalProps) {
  const [drafts, setDrafts] = useState<Record<string, EditableCaptureDraft>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    setDrafts((prev) => {
      const next: Record<string, EditableCaptureDraft> = {};
      for (const cap of captures) {
        next[cap.id] = prev[cap.id] ?? {
          id: cap.id,
          checked: true,
          projectId: cap.projectId,
          command: cap.command,
          summary: cap.summary,
        };
      }
      return next;
    });
  }, [captures]);

  const projectOptions = useMemo(() => {
    const existingIds = new Set(projects.map((p) => p.id));
    const detectedExtras: Array<{ id: string; label: string }> = [];
    const seenExtra = new Set<string>();

    for (const cap of captures) {
      if (!existingIds.has(cap.projectId) && !seenExtra.has(cap.projectId)) {
        seenExtra.add(cap.projectId);
        detectedExtras.push({
          id: cap.projectId,
          label: `${cap.projectName}（新识别项目${cap.projectPath ? ` · ${cap.projectPath}` : ""}）`,
        });
      }
    }

    return [
      ...detectedExtras,
      ...projects.map((p) => ({
        id: p.id,
        label: p.rootPath ? `${p.name} (${p.rootPath})` : p.name,
      })),
    ];
  }, [captures, projects]);

  const distinctDetectedProjects = useMemo(() => {
    const ids = new Set(captures.map((c) => drafts[c.id]?.projectId ?? c.projectId));
    return ids.size;
  }, [captures, drafts]);

  const sharedProjectId =
    distinctDetectedProjects === 1 && captures[0]
      ? (drafts[captures[0].id]?.projectId ?? captures[0].projectId)
      : "";

  const checkedCount = captures.filter((c) => drafts[c.id]?.checked ?? true).length;
  const allChecked = captures.length > 0 && checkedCount === captures.length;

  const updateDraft = (id: string, patch: Partial<EditableCaptureDraft>) => {
    setDrafts((prev) => {
      const current = prev[id];
      if (!current) return prev;
      return {
        ...prev,
        [id]: { ...current, ...patch },
      };
    });
  };

  const applySharedProject = (nextProjectId: string) => {
    setDrafts((prev) => {
      const next: Record<string, EditableCaptureDraft> = {};
      for (const cap of captures) {
        const current = prev[cap.id] ?? {
          id: cap.id,
          checked: true,
          projectId: cap.projectId,
          command: cap.command,
          summary: cap.summary,
        };
        next[cap.id] = { ...current, projectId: nextProjectId };
      }
      return next;
    });
  };

  const toggleAll = () => {
    const targetChecked = !allChecked;
    setDrafts((prev) => {
      const next: Record<string, EditableCaptureDraft> = {};
      for (const cap of captures) {
        const current = prev[cap.id];
        if (current) {
          next[cap.id] = { ...current, checked: targetChecked };
        }
      }
      return next;
    });
  };

  const handleConfirm = async (e: React.FormEvent) => {
    e.preventDefault();
    const selectedItems: ConfirmPendingItem[] = [];
    for (const cap of captures) {
      const d = drafts[cap.id];
      if (!d || !d.checked) continue;
      if (!d.command.trim()) {
        setError("已勾选的命令行内容不能为空");
        return;
      }
      selectedItems.push({
        id: cap.id,
        projectId: d.projectId,
        command: d.command,
        summary: d.summary,
      });
    }
    if (selectedItems.length === 0) {
      setError("请至少勾选一条指令，或点击「全部忽略」");
      return;
    }

    setError("");
    setBusy(true);
    try {
      await onConfirm(
        selectedItems,
        captures.map((c) => c.id)
      );
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDiscardAll = async () => {
    setError("");
    setBusy(true);
    try {
      await onDiscardAll(captures.map((c) => c.id));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onPostpone}>
      <form
        className="modal-card pending-modal-card"
        onClick={(e) => e.stopPropagation()}
        onSubmit={handleConfirm}
      >
        <div className="modal-title-row">
          <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
            <span style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
              <Sparkles size={15} color="var(--accent)" />
              <h3 style={{ margin: 0, fontSize: 14 }}>
                自动抓取到 {captures.length} 条新指令
              </h3>
            </span>
            <small style={{ color: "var(--text-secondary)", fontSize: 11.5 }}>
              请确认要保存的命令行，确认后才会写入 CmdCatch 指令库
            </small>
          </div>
          {captures.length > 1 && (
            <button
              type="button"
              className="btn-secondary batch-btn"
              onClick={toggleAll}
            >
              {allChecked ? "取消全选" : "全选"}
            </button>
          )}
        </div>

        {distinctDetectedProjects === 1 && projectOptions.length > 0 && (
          <div className="pending-project-bar">
            <span style={{ fontSize: 12, color: "var(--text-secondary)", flexShrink: 0 }}>
              保存到项目
            </span>
            <select
              className="select-input"
              style={{ flex: 1, minWidth: 0 }}
              value={sharedProjectId}
              onChange={(e) => applySharedProject(e.target.value)}
            >
              {projectOptions.map((opt) => (
                <option key={opt.id} value={opt.id}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>
        )}

        <div className="pending-capture-list">
          {captures.map((cap) => {
            const draft = drafts[cap.id] ?? {
              id: cap.id,
              checked: true,
              projectId: cap.projectId,
              command: cap.command,
              summary: cap.summary,
            };

            return (
              <div
                key={cap.id}
                className={`pending-capture-item ${draft.checked ? "checked" : "unchecked"}`}
              >
                <div className="pending-item-top">
                  <button
                    type="button"
                    className={`row-check ${draft.checked ? "checked" : ""}`}
                    style={{ opacity: 1 }}
                    onClick={() => updateDraft(cap.id, { checked: !draft.checked })}
                    title={draft.checked ? "取消勾选" : "勾选保存"}
                  >
                    {draft.checked && <Check size={11} strokeWidth={3} />}
                  </button>

                  <input
                    className="text-input pending-summary-input"
                    value={draft.summary}
                    onChange={(e) => updateDraft(cap.id, { summary: e.target.value })}
                    placeholder="备注 / 摘要（可选）"
                  />

                  <span className="pill">{cap.sourceAgent}</span>

                  {cap.safetyWarning && (
                    <span
                      className={`pill ${cap.safetyWarning.hasHighRisk ? "danger" : "warn"}`}
                      title={cap.safetyWarning.reasons.join("；")}
                    >
                      <AlertTriangle size={10} style={{ verticalAlign: "-1px", marginRight: 3 }} />
                      {cap.safetyWarning.hasHighRisk ? "高危" : "占位符"}
                    </span>
                  )}
                </div>

                {distinctDetectedProjects > 1 && (
                  <select
                    className="select-input"
                    style={{ fontSize: 11.5, padding: "4px 8px" }}
                    value={draft.projectId}
                    onChange={(e) => updateDraft(cap.id, { projectId: e.target.value })}
                  >
                    {projectOptions.map((opt) => (
                      <option key={opt.id} value={opt.id}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                )}

                <textarea
                  className="textarea-input pending-command-input"
                  rows={Math.min(4, Math.max(1, draft.command.split("\n").length))}
                  value={draft.command}
                  onChange={(e) => {
                    updateDraft(cap.id, { command: e.target.value });
                    if (error) setError("");
                  }}
                />
              </div>
            );
          })}
        </div>

        {error && <div className="form-error">{error}</div>}

        <div className="pending-modal-footer">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={handleDiscardAll}
            >
              全部忽略
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={busy}
              onClick={onPostpone}
            >
              稍后处理
            </button>
          </div>
          <button
            type="submit"
            className="btn-primary"
            disabled={busy || checkedCount === 0}
          >
            {busy ? "保存中..." : `确认保存 (${checkedCount} 条)`}
          </button>
        </div>
      </form>
    </div>
  );
}
