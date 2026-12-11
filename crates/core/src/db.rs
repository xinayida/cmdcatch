use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::models::{
    AppSettings, CommandRecord, Project, UNCATEGORIZED_PROJECT_ID, UNCATEGORIZED_PROJECT_NAME,
};
use crate::parser::normalize_command;
use crate::project::ResolvedProject;
use crate::safety::inspect_command;

pub struct Store {
    conn: Connection,
    path: PathBuf,
}

impl Store {
    pub fn default_db_path() -> PathBuf {
        if let Ok(custom) = std::env::var("CMDCATCH_DB_PATH") {
            if !custom.trim().is_empty() {
                return PathBuf::from(custom);
            }
        }
        let base = dirs::data_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("CmdCatch").join("cmdcatch.db")
    }

    pub fn open_default() -> Result<Self> {
        Self::open(&Self::default_db_path())
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create db directory {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open sqlite db {}", path.display()))?;

        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA busy_timeout = 5000;
            PRAGMA foreign_keys = ON;
            ",
        )?;

        let store = Self {
            conn,
            path: path.to_path_buf(),
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                root_path TEXT UNIQUE,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS commands (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                command TEXT NOT NULL,
                normalized_hash TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                source_agent TEXT NOT NULL DEFAULT 'antigravity',
                conversation_id TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                seen_count INTEGER NOT NULL DEFAULT 1,
                run_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                last_seen_at TEXT NOT NULL,
                last_run_at TEXT,
                UNIQUE(project_id, normalized_hash),
                FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_commands_project_seen
                ON commands(project_id, pinned DESC, last_seen_at DESC);

            CREATE TABLE IF NOT EXISTS transcript_cursors (
                conversation_id TEXT PRIMARY KEY,
                transcript_path TEXT NOT NULL,
                byte_offset INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            ",
        )?;

        // Ensure the built-in「未归类」project always exists.
        let now = now_rfc3339();
        self.conn.execute(
            "
            INSERT OR IGNORE INTO projects (id, name, root_path, created_at, updated_at)
            VALUES (?1, ?2, NULL, ?3, ?3)
            ",
            params![UNCATEGORIZED_PROJECT_ID, UNCATEGORIZED_PROJECT_NAME, now],
        )?;

        Ok(())
    }

    pub fn ensure_project(&self, proj: &ResolvedProject) -> Result<()> {
        let now = now_rfc3339();
        self.conn.execute(
            "
            INSERT INTO projects (id, name, root_path, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?4)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                root_path = COALESCE(excluded.root_path, projects.root_path),
                updated_at = excluded.updated_at
            ",
            params![proj.id, proj.name, proj.root_path, now],
        )?;
        Ok(())
    }

    /// Upserts a command under the resolved project, deduplicating by normalized command hash.
    pub fn upsert_command(
        &self,
        proj: &ResolvedProject,
        raw_command: &str,
        summary: &str,
        source_agent: &str,
        conversation_id: Option<&str>,
    ) -> Result<String> {
        self.ensure_project(proj)?;

        let normalized = normalize_command(raw_command);
        let hash = hash_command(&normalized);
        let now = now_rfc3339();
        let clean_summary = summary.trim();

        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM commands WHERE project_id = ?1 AND normalized_hash = ?2",
                params![proj.id, hash],
                |row| row.get(0),
            )
            .optional()?;

        if let Some(id) = existing_id {
            self.conn.execute(
                "
                UPDATE commands
                SET seen_count = seen_count + 1,
                    last_seen_at = ?1,
                    summary = CASE
                        WHEN summary = '' AND ?2 != '' THEN ?2
                        ELSE summary
                    END,
                    conversation_id = COALESCE(?3, conversation_id)
                WHERE id = ?4
                ",
                params![now, clean_summary, conversation_id, id],
            )?;
            self.touch_project(&proj.id, &now)?;
            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            self.conn.execute(
                "
                INSERT INTO commands (
                    id, project_id, command, normalized_hash, summary,
                    source_agent, conversation_id, pinned, seen_count, run_count,
                    created_at, last_seen_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 1, 0, ?8, ?8)
                ",
                params![
                    id,
                    proj.id,
                    normalized,
                    hash,
                    clean_summary,
                    source_agent,
                    conversation_id,
                    now
                ],
            )?;
            self.touch_project(&proj.id, &now)?;
            Ok(id)
        }
    }

    fn touch_project(&self, project_id: &str, now: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE projects SET updated_at = ?1 WHERE id = ?2",
            params![now, project_id],
        )?;
        Ok(())
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare(
            "
            SELECT
                p.id,
                p.name,
                p.root_path,
                COUNT(c.id) AS command_count,
                COALESCE(MAX(c.last_seen_at), p.updated_at) AS last_activity_at
            FROM projects p
            LEFT JOIN commands c ON c.project_id = p.id
            GROUP BY p.id
            HAVING command_count > 0 OR p.id = ?1
            ORDER BY
                CASE WHEN p.id = ?1 THEN 1 ELSE 0 END ASC,
                last_activity_at DESC
            ",
        )?;

        let rows = stmt.query_map(params![UNCATEGORIZED_PROJECT_ID], |row| {
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
                root_path: row.get(2)?,
                command_count: row.get(3)?,
                last_activity_at: row.get(4)?,
            })
        })?;

        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        Ok(projects)
    }

    pub fn list_commands(
        &self,
        project_id: Option<&str>,
        query: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Vec<CommandRecord>> {
        let mut sql = String::from(
            "
            SELECT
                c.id,
                c.project_id,
                p.name,
                p.root_path,
                c.command,
                c.summary,
                c.source_agent,
                c.conversation_id,
                c.pinned,
                c.seen_count,
                c.run_count,
                c.created_at,
                c.last_seen_at,
                c.last_run_at
            FROM commands c
            JOIN projects p ON p.id = c.project_id
            WHERE 1 = 1
            ",
        );

        let mut params_vec: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(pid) = project_id.filter(|s| !s.trim().is_empty() && *s != "all") {
            sql.push_str(" AND c.project_id = ?");
            params_vec.push(Box::new(pid.to_string()));
        }

        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let pattern = format!("%{}%", q);
            sql.push_str(" AND (c.command LIKE ? OR c.summary LIKE ? OR p.name LIKE ?)");
            params_vec.push(Box::new(pattern.clone()));
            params_vec.push(Box::new(pattern.clone()));
            params_vec.push(Box::new(pattern));
        }

        sql.push_str(" ORDER BY c.pinned DESC, c.last_seen_at DESC");

        if let Some(lim) = limit {
            sql.push_str(&format!(" LIMIT {}", lim));
        }

        let param_refs: Vec<&dyn rusqlite::ToSql> =
            params_vec.iter().map(|b| b.as_ref()).collect();

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(param_refs.as_slice(), |row| {
            let command: String = row.get(4)?;
            let safety_warning = inspect_command(&command);
            Ok(CommandRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                project_name: row.get(2)?,
                project_path: row.get(3)?,
                command,
                summary: row.get(5)?,
                source_agent: row.get(6)?,
                conversation_id: row.get(7)?,
                pinned: row.get::<_, i64>(8)? != 0,
                seen_count: row.get(9)?,
                run_count: row.get(10)?,
                created_at: row.get(11)?,
                last_seen_at: row.get(12)?,
                last_run_at: row.get(13)?,
                safety_warning,
            })
        })?;

        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn get_command(&self, id: &str) -> Result<Option<CommandRecord>> {
        let mut stmt = self.conn.prepare(
            "
            SELECT
                c.id,
                c.project_id,
                p.name,
                p.root_path,
                c.command,
                c.summary,
                c.source_agent,
                c.conversation_id,
                c.pinned,
                c.seen_count,
                c.run_count,
                c.created_at,
                c.last_seen_at,
                c.last_run_at
            FROM commands c
            JOIN projects p ON p.id = c.project_id
            WHERE c.id = ?1
            ",
        )?;

        let rec = stmt
            .query_row(params![id], |row| {
                let command: String = row.get(4)?;
                let safety_warning = inspect_command(&command);
                Ok(CommandRecord {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    project_name: row.get(2)?,
                    project_path: row.get(3)?,
                    command,
                    summary: row.get(5)?,
                    source_agent: row.get(6)?,
                    conversation_id: row.get(7)?,
                    pinned: row.get::<_, i64>(8)? != 0,
                    seen_count: row.get(9)?,
                    run_count: row.get(10)?,
                    created_at: row.get(11)?,
                    last_seen_at: row.get(12)?,
                    last_run_at: row.get(13)?,
                    safety_warning,
                })
            })
            .optional()?;

        Ok(rec)
    }

    pub fn toggle_pin(&self, id: &str) -> Result<bool> {
        let current: Option<i64> = self
            .conn
            .query_row(
                "SELECT pinned FROM commands WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;

        let next = match current {
            Some(v) => v == 0,
            None => anyhow::bail!("command not found: {}", id),
        };

        self.conn.execute(
            "UPDATE commands SET pinned = ?1 WHERE id = ?2",
            params![if next { 1 } else { 0 }, id],
        )?;
        Ok(next)
    }

    pub fn update_command(&self, id: &str, command: &str, summary: &str) -> Result<()> {
        let normalized = normalize_command(command);
        let hash = hash_command(&normalized);
        self.conn.execute(
            "UPDATE commands SET command = ?1, normalized_hash = ?2, summary = ?3 WHERE id = ?4",
            params![normalized, hash, summary.trim(), id],
        )?;
        Ok(())
    }

    pub fn delete_command(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM commands WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn record_run(&self, id: &str) -> Result<()> {
        let now = now_rfc3339();
        self.conn.execute(
            "UPDATE commands SET run_count = run_count + 1, last_run_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }

    pub fn get_cursor(&self, conversation_id: &str) -> Result<u64> {
        let offset: Option<i64> = self
            .conn
            .query_row(
                "SELECT byte_offset FROM transcript_cursors WHERE conversation_id = ?1",
                params![conversation_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(offset.unwrap_or(0).max(0) as u64)
    }

    pub fn set_cursor(
        &self,
        conversation_id: &str,
        transcript_path: &str,
        byte_offset: u64,
    ) -> Result<()> {
        let now = now_rfc3339();
        self.conn.execute(
            "
            INSERT INTO transcript_cursors (conversation_id, transcript_path, byte_offset, updated_at)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(conversation_id) DO UPDATE SET
                transcript_path = excluded.transcript_path,
                byte_offset = excluded.byte_offset,
                updated_at = excluded.updated_at
            ",
            params![conversation_id, transcript_path, byte_offset as i64, now],
        )?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'app_settings'",
                [],
                |row| row.get(0),
            )
            .optional()?;

        match json {
            Some(s) => Ok(serde_json::from_str(&s).unwrap_or_default()),
            None => Ok(AppSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let json = serde_json::to_string(settings)?;
        self.conn.execute(
            "
            INSERT INTO settings (key, value) VALUES ('app_settings', ?1)
            ON CONFLICT(key) DO UPDATE SET value = excluded.value
            ",
            params![json],
        )?;
        Ok(())
    }
}

fn hash_command(normalized: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn dedups_commands_and_sorts_pinned_first() {
        let dir = tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();

        let proj = ResolvedProject {
            id: "proj_demo".to_string(),
            name: "demo".to_string(),
            root_path: Some("/Users/dev/demo".to_string()),
        };

        let id1 = store
            .upsert_command(&proj, "npm run dev", "启动开发服务", "antigravity", Some("c1"))
            .unwrap();
        let id1_dup = store
            .upsert_command(&proj, "npm run dev  ", "", "antigravity", Some("c2"))
            .unwrap();
        assert_eq!(id1, id1_dup);

        let id2 = store
            .upsert_command(&proj, "rm -rf dist", "清理构建产物", "antigravity", Some("c2"))
            .unwrap();

        let pinned = store.toggle_pin(&id1).unwrap();
        assert!(pinned);

        let list = store.list_commands(Some("proj_demo"), None, None).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, id1);
        assert_eq!(list[0].seen_count, 2);
        assert_eq!(list[0].summary, "启动开发服务");
        assert!(list[0].pinned);

        assert_eq!(list[1].id, id2);
        assert!(list[1].safety_warning.as_ref().unwrap().has_high_risk);
    }
}
