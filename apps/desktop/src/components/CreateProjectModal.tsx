import { useState } from "react";
import { FolderOpen } from "lucide-react";
import * as api from "../api";
import type { Project } from "../types";

interface CreateProjectModalProps {
  onCancel: () => void;
  onCreated: (project: Project) => Promise<void> | void;
}

export function CreateProjectModal({
  onCancel,
  onCreated,
}: CreateProjectModalProps) {
  const [name, setName] = useState("");
  const [rootPath, setRootPath] = useState("");
  const [picking, setPicking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  const handlePickDir = async () => {
    setError("");
    setPicking(true);
    try {
      const picked = await api.pickProjectDirectory();
      if (picked) {
        setRootPath(picked);
        if (!name.trim()) {
          const parts = picked.split("/").filter(Boolean);
          const base = parts[parts.length - 1];
          if (base) setName(base);
        }
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setPicking(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanName = name.trim();
    const cleanPath = rootPath.trim();
    if (!cleanName) {
      setError("请输入项目名称");
      return;
    }
    if (!cleanPath) {
      setError("请选择或输入项目路径");
      return;
    }

    setError("");
    setSaving(true);
    try {
      const project = await api.createProject(cleanName, cleanPath);
      await onCreated(project);
    } catch (err) {
      setError(String(err));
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
        <h3 style={{ margin: 0, fontSize: 14 }}>新建项目</h3>

        <label className="field-label">
          <span>项目名称</span>
          <input
            autoFocus
            className="text-input"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="例如：my-webapp"
          />
        </label>

        <div className="field-label">
          <span>项目路径</span>
          <div className="path-picker-row">
            <input
              className="text-input"
              style={{ flex: 1, fontFamily: "var(--font-mono)" }}
              value={rootPath}
              onChange={(e) => setRootPath(e.target.value)}
              placeholder="/Users/you/workspace/my-webapp"
            />
            <button
              type="button"
              className="btn-secondary"
              disabled={picking}
              onClick={handlePickDir}
              style={{ display: "inline-flex", alignItems: "center", gap: 5, flexShrink: 0 }}
            >
              <FolderOpen size={13} />
              <span>{picking ? "选择中..." : "选择路径…"}</span>
            </button>
          </div>
          <small>打开终端时会自动切换到该目录；同一路径下抓取到的命令也会自动归入该项目</small>
        </div>

        {error && <div className="form-error">{error}</div>}

        <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
          <button type="button" className="btn-secondary" onClick={onCancel}>
            取消
          </button>
          <button type="submit" className="btn-primary" disabled={saving}>
            {saving ? "创建中..." : "创建项目"}
          </button>
        </div>
      </form>
    </div>
  );
}
