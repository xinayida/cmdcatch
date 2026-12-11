import { Folder, Inbox, Layers } from "lucide-react";
import type { Project } from "../types";

interface ProjectSidebarProps {
  projects: Project[];
  selectedProjectId: string;
  onSelect: (projectId: string) => void;
}

export function ProjectSidebar({
  projects,
  selectedProjectId,
  onSelect,
}: ProjectSidebarProps) {
  const totalCount = projects.reduce((sum, p) => sum + p.commandCount, 0);

  return (
    <aside className="project-sidebar">
      <div className="sidebar-label">项目分组</div>

      <button
        type="button"
        className={`project-item ${selectedProjectId === "all" ? "selected" : ""}`}
        onClick={() => onSelect("all")}
      >
        <span className="project-item-name">
          <Layers size={14} />
          <span>全部项目</span>
        </span>
        <span className="count-badge">{totalCount}</span>
      </button>

      {projects.map((proj) => {
        const isUncategorized = proj.id === "uncategorized";
        return (
          <button
            key={proj.id}
            type="button"
            className={`project-item ${selectedProjectId === proj.id ? "selected" : ""}`}
            onClick={() => onSelect(proj.id)}
            title={proj.rootPath ?? "无对应工程目录，打开终端后直接执行"}
          >
            <span className="project-item-name">
              {isUncategorized ? <Inbox size={14} /> : <Folder size={14} />}
              <span>{proj.name}</span>
            </span>
            <span className="count-badge">{proj.commandCount}</span>
          </button>
        );
      })}
    </aside>
  );
}
