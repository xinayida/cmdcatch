import { AlertTriangle, Terminal } from "lucide-react";
import type { CommandRecord } from "../types";

interface CommandPreviewProps {
  command: CommandRecord | null;
}

export function CommandPreview({ command }: CommandPreviewProps) {
  if (!command) return null;

  return (
    <div className="preview-panel">
      <div className="preview-header">
        <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
          <Terminal size={13} />
          <span>{command.projectName}</span>
          <span className="preview-path">
            {command.projectPath ?? "（无归属工程，打开终端直接执行）"}
          </span>
        </span>
        <span>
          {command.sourceAgent === "manual" ? "手动录入" : `来源: ${command.sourceAgent}`} · 出现{" "}
          {command.seenCount} 次 · 执行 {command.runCount} 次
        </span>
      </div>

      <pre className="preview-code">{command.command}</pre>

      {command.safetyWarning && (
        <div
          className={`safety-note ${command.safetyWarning.hasHighRisk ? "danger" : ""}`}
        >
          <AlertTriangle size={13} />
          <span>
            {command.safetyWarning.reasons.join("；")} — 按 ⌘↵ 也将自动降级为仅填充不回车
          </span>
        </div>
      )}
    </div>
  );
}
