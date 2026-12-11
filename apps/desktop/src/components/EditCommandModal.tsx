import { useState } from "react";
import type { CommandRecord } from "../types";

interface EditCommandModalProps {
  record: CommandRecord;
  onCancel: () => void;
  onSave: (command: string, summary: string) => Promise<void>;
}

export function EditCommandModal({
  record,
  onCancel,
  onSave,
}: EditCommandModalProps) {
  const [command, setCommand] = useState(record.command);
  const [summary, setSummary] = useState(record.summary);
  const [saving, setSaving] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!command.trim()) return;
    setSaving(true);
    try {
      await onSave(command, summary);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onCancel}>
      <form
        className="modal-card"
        onClick={(e) => e.stopPropagation()}
        onSubmit={handleSubmit}
      >
        <h3 style={{ margin: 0, fontSize: 14 }}>编辑指令与备注</h3>

        <label className="field-label">
          <span>备注 / 摘要</span>
          <input
            className="text-input"
            value={summary}
            onChange={(e) => setSummary(e.target.value)}
            placeholder="例如：启动前端开发服务器"
          />
        </label>

        <label className="field-label">
          <span>命令行内容</span>
          <textarea
            className="textarea-input"
            rows={5}
            value={command}
            onChange={(e) => setCommand(e.target.value)}
          />
        </label>

        <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
          <button type="button" className="btn-secondary" onClick={onCancel}>
            取消
          </button>
          <button type="submit" className="btn-primary" disabled={saving}>
            {saving ? "保存中..." : "保存"}
          </button>
        </div>
      </form>
    </div>
  );
}
