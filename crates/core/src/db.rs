use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::models::{
    AppSettings, CommandRecord, ConfirmPendingItem, PendingCapture, Project,
    UNCATEGORIZED_PROJECT_ID, UNCATEGORIZED_PROJECT_NAME,
};
use crate::parser::normalize_command;
use crate::project::{from_project_path, normalize_project_path, ResolvedProject};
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

            CREATE TABLE IF NOT EXISTS pending_captures (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                project_name TEXT NOT NULL,
                project_path TEXT,
                command TEXT NOT NULL,
                normalized_hash TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                source_agent TEXT NOT NULL DEFAULT 'antigravity',
                conversation_id TEXT,
                prompted INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                UNIQUE(project_id, normalized_hash)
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
                root_path = COALESCE(projects.root_path, excluded.root_path),
                updated_at = excluded.updated_at
            ",
            params![proj.id, proj.name, proj.root_path, now],
        )?;
        Ok(())
    }

    pub fn create_project(&self, name: &str, root_path: Option<&str>) -> Result<Project> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            anyhow::bail!("项目名称不能为空");
        }

        let clean_path = root_path
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| normalize_project_path(Path::new(s)));

        let id = match &clean_path {
            Some(p) => from_project_path(Path::new(p)).id,
            None => format!("proj_{}", &Uuid::new_v4().simple().to_string()[..16]),
        };

        if let Some(ref p) = clean_path {
            let existing: Option<(String, String)> = self
                .conn
                .query_row(
                    "SELECT id, name FROM projects WHERE id = ?1 OR root_path = ?2",
                    params![id, p],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((_, existing_name)) = existing {
                anyhow::bail!("该路径已存在对应项目：{}", existing_name);
            }
        }

        let now = now_rfc3339();
        self.conn.execute(
            "
            INSERT INTO projects (id, name, root_path, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?4)
            ",
            params![id, clean_name, clean_path, now],
        )?;

        Ok(Project {
            id,
            name: clean_name.to_string(),
            root_path: clean_path,
            command_count: 0,
            last_activity_at: now,
        })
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

    pub fn move_commands(
        &mut self,
        command_ids: &[String],
        target_project_id: &str,
    ) -> Result<usize> {
        let target_exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?1)",
            params![target_project_id],
            |row| row.get(0),
        )?;
        if !target_exists {
            anyhow::bail!("目标项目不存在: {}", target_project_id);
        }

        let mut unique_ids = Vec::new();
        let mut seen = HashSet::new();
        for id in command_ids {
            let trimmed = id.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                unique_ids.push(trimmed.to_string());
            }
        }
        if unique_ids.is_empty() {
            return Ok(0);
        }

        let now = now_rfc3339();
        let tx = self.conn.transaction()?;
        let mut moved = 0usize;

        for cmd_id in &unique_ids {
            let src: Option<(
                String,
                String,
                String,
                i64,
                i64,
                i64,
                String,
                Option<String>,
            )> = tx
                .query_row(
                    "
                    SELECT project_id, normalized_hash, summary, pinned, seen_count, run_count, last_seen_at, last_run_at
                    FROM commands
                    WHERE id = ?1
                    ",
                    params![cmd_id],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                            row.get(7)?,
                        ))
                    },
                )
                .optional()?;

            let Some((
                src_project_id,
                normalized_hash,
                src_summary,
                src_pinned,
                src_seen,
                src_run,
                src_last_seen,
                src_last_run,
            )) = src
            else {
                continue;
            };

            if src_project_id == target_project_id {
                continue;
            }

            let existing: Option<(String, String, i64, i64, i64, String, Option<String>)> = tx
                .query_row(
                    "
                    SELECT id, summary, pinned, seen_count, run_count, last_seen_at, last_run_at
                    FROM commands
                    WHERE project_id = ?1 AND normalized_hash = ?2
                    ",
                    params![target_project_id, normalized_hash],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                        ))
                    },
                )
                .optional()?;

            if let Some((
                existing_id,
                existing_summary,
                existing_pinned,
                existing_seen,
                existing_run,
                existing_last_seen,
                existing_last_run,
            )) = existing
            {
                let merged_summary = if existing_summary.trim().is_empty() {
                    src_summary
                } else {
                    existing_summary
                };
                let merged_pinned = if existing_pinned != 0 || src_pinned != 0 {
                    1
                } else {
                    0
                };
                let merged_seen = existing_seen + src_seen;
                let merged_run = existing_run + src_run;
                let merged_last_seen = if src_last_seen > existing_last_seen {
                    src_last_seen
                } else {
                    existing_last_seen
                };
                let merged_last_run = match (existing_last_run, src_last_run) {
                    (Some(a), Some(b)) => Some(if b > a { b } else { a }),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };

                tx.execute(
                    "
                    UPDATE commands
                    SET summary = ?1,
                        pinned = ?2,
                        seen_count = ?3,
                        run_count = ?4,
                        last_seen_at = ?5,
                        last_run_at = ?6
                    WHERE id = ?7
                    ",
                    params![
                        merged_summary,
                        merged_pinned,
                        merged_seen,
                        merged_run,
                        merged_last_seen,
                        merged_last_run,
                        existing_id
                    ],
                )?;
                tx.execute("DELETE FROM commands WHERE id = ?1", params![cmd_id])?;
            } else {
                tx.execute(
                    "UPDATE commands SET project_id = ?1 WHERE id = ?2",
                    params![target_project_id, cmd_id],
                )?;
            }

            moved += 1;
        }

        if moved > 0 {
            tx.execute(
                "UPDATE projects SET updated_at = ?1 WHERE id = ?2",
                params![now, target_project_id],
            )?;
        }

        tx.commit()?;
        Ok(moved)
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

    /// Manually adds a command into an existing project (deduplicated by normalized hash).
    pub fn add_manual_command(
        &self,
        project_id: &str,
        raw_command: &str,
        summary: &str,
        pinned: bool,
    ) -> Result<CommandRecord> {
        let normalized = normalize_command(raw_command);
        if normalized.is_empty() {
            anyhow::bail!("命令行内容不能为空");
        }

        let target_id = if project_id.trim().is_empty() {
            UNCATEGORIZED_PROJECT_ID
        } else {
            project_id.trim()
        };

        let project_exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?1)",
            params![target_id],
            |row| row.get(0),
        )?;
        if !project_exists {
            anyhow::bail!("目标项目不存在: {}", target_id);
        }

        let hash = hash_command(&normalized);
        let now = now_rfc3339();
        let clean_summary = summary.trim();

        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM commands WHERE project_id = ?1 AND normalized_hash = ?2",
                params![target_id, hash],
                |row| row.get(0),
            )
            .optional()?;

        let saved_id = if let Some(id) = existing_id {
            self.conn.execute(
                "
                UPDATE commands
                SET seen_count = seen_count + 1,
                    last_seen_at = ?1,
                    summary = CASE
                        WHEN ?2 != '' THEN ?2
                        ELSE summary
                    END,
                    pinned = CASE
                        WHEN ?3 != 0 THEN 1
                        ELSE pinned
                    END
                WHERE id = ?4
                ",
                params![now, clean_summary, if pinned { 1 } else { 0 }, id],
            )?;
            id
        } else {
            let id = Uuid::new_v4().to_string();
            self.conn.execute(
                "
                INSERT INTO commands (
                    id, project_id, command, normalized_hash, summary,
                    source_agent, conversation_id, pinned, seen_count, run_count,
                    created_at, last_seen_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, 'manual', NULL, ?6, 1, 0, ?7, ?7)
                ",
                params![
                    id,
                    target_id,
                    normalized,
                    hash,
                    clean_summary,
                    if pinned { 1 } else { 0 },
                    now
                ],
            )?;
            id
        };

        self.touch_project(target_id, &now)?;
        self.get_command(&saved_id)?
            .context("failed to reload saved manual command")
    }

    /// Queues an auto-captured command for user confirmation before saving into `commands`.
    /// Returns `Ok(None)` if the command is empty or already exists in `commands` for this project.
    pub fn enqueue_pending_capture(
        &self,
        proj: &ResolvedProject,
        raw_command: &str,
        summary: &str,
        source_agent: &str,
        conversation_id: Option<&str>,
    ) -> Result<Option<String>> {
        let normalized = normalize_command(raw_command);
        if normalized.is_empty() {
            return Ok(None);
        }

        let hash = hash_command(&normalized);
        let now = now_rfc3339();
        let clean_summary = summary.trim();

        let existing_saved_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM commands WHERE project_id = ?1 AND normalized_hash = ?2",
                params![proj.id, hash],
                |row| row.get(0),
            )
            .optional()?;

        if let Some(saved_id) = existing_saved_id {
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
                params![now, clean_summary, conversation_id, saved_id],
            )?;
            self.touch_project(&proj.id, &now)?;
            return Ok(None);
        }

        let existing_proj: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT name, root_path FROM projects WHERE id = ?1",
                params![proj.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        let (proj_name, proj_path) = match existing_proj {
            Some((name, path)) => (name, path.or_else(|| proj.root_path.clone())),
            None => (proj.name.clone(), proj.root_path.clone()),
        };

        let existing_pending_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM pending_captures WHERE project_id = ?1 AND normalized_hash = ?2",
                params![proj.id, hash],
                |row| row.get(0),
            )
            .optional()?;

        if let Some(id) = existing_pending_id {
            self.conn.execute(
                "
                UPDATE pending_captures
                SET project_name = ?1,
                    project_path = COALESCE(?2, project_path),
                    summary = CASE
                        WHEN summary = '' AND ?3 != '' THEN ?3
                        ELSE summary
                    END,
                    conversation_id = COALESCE(?4, conversation_id),
                    prompted = 0,
                    created_at = ?5
                WHERE id = ?6
                ",
                params![proj_name, proj_path, clean_summary, conversation_id, now, id],
            )?;
            Ok(Some(id))
        } else {
            let id = Uuid::new_v4().to_string();
            self.conn.execute(
                "
                INSERT INTO pending_captures (
                    id, project_id, project_name, project_path, command, normalized_hash,
                    summary, source_agent, conversation_id, prompted, created_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)
                ",
                params![
                    id,
                    proj.id,
                    proj_name,
                    proj_path,
                    normalized,
                    hash,
                    clean_summary,
                    source_agent,
                    conversation_id,
                    now
                ],
            )?;
            Ok(Some(id))
        }
    }

    pub fn list_pending_captures(&self) -> Result<Vec<PendingCapture>> {
        let mut stmt = self.conn.prepare(
            "
            SELECT
                pc.id,
                pc.project_id,
                COALESCE(p.name, pc.project_name) AS project_name,
                COALESCE(p.root_path, pc.project_path) AS project_path,
                pc.command,
                pc.summary,
                pc.source_agent,
                pc.conversation_id,
                pc.prompted,
                pc.created_at
            FROM pending_captures pc
            LEFT JOIN projects p ON p.id = pc.project_id
            ORDER BY pc.created_at ASC
            ",
        )?;

        let rows = stmt.query_map([], |row| {
            let command: String = row.get(4)?;
            let safety_warning = inspect_command(&command);
            Ok(PendingCapture {
                id: row.get(0)?,
                project_id: row.get(1)?,
                project_name: row.get(2)?,
                project_path: row.get(3)?,
                command,
                summary: row.get(5)?,
                source_agent: row.get(6)?,
                conversation_id: row.get(7)?,
                prompted: row.get::<_, i64>(8)? != 0,
                created_at: row.get(9)?,
                safety_warning,
            })
        })?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    pub fn count_pending_captures(&self) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM pending_captures",
            [],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    pub fn has_unprompted_pending_captures(&self) -> Result<bool> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pending_captures WHERE prompted = 0)",
            [],
            |row| row.get(0),
        )?;
        Ok(exists)
    }

    pub fn mark_pending_captures_prompted(&self) -> Result<()> {
        self.conn.execute(
            "UPDATE pending_captures SET prompted = 1 WHERE prompted = 0",
            [],
        )?;
        Ok(())
    }

    /// Confirms selected pending captures, persists them into `commands`, and clears processed pending items.
    pub fn confirm_pending_captures(
        &mut self,
        items: &[ConfirmPendingItem],
        clear_ids: &[String],
    ) -> Result<Vec<CommandRecord>> {
        let now = now_rfc3339();
        let tx = self.conn.transaction()?;
        let mut saved_ids = Vec::new();
        let mut to_delete: HashSet<String> = clear_ids
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        for item in items {
            let pending_id = item.id.trim();
            if !pending_id.is_empty() {
                to_delete.insert(pending_id.to_string());
            }

            let normalized = normalize_command(&item.command);
            if normalized.is_empty() {
                anyhow::bail!("待保存的命令行内容不能为空");
            }
            let hash = hash_command(&normalized);
            let clean_summary = item.summary.trim();

            let pending_meta: Option<(String, String, Option<String>, String, Option<String>)> =
                if pending_id.is_empty() {
                    None
                } else {
                    tx.query_row(
                        "
                        SELECT project_id, project_name, project_path, source_agent, conversation_id
                        FROM pending_captures
                        WHERE id = ?1
                        ",
                        params![pending_id],
                        |row| {
                            Ok((
                                row.get(0)?,
                                row.get(1)?,
                                row.get(2)?,
                                row.get(3)?,
                                row.get(4)?,
                            ))
                        },
                    )
                    .optional()?
                };

            let target_project_id = if item.project_id.trim().is_empty() {
                pending_meta
                    .as_ref()
                    .map(|m| m.0.clone())
                    .unwrap_or_else(|| UNCATEGORIZED_PROJECT_ID.to_string())
            } else {
                item.project_id.trim().to_string()
            };

            let project_exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?1)",
                params![target_project_id],
                |row| row.get(0),
            )?;

            if !project_exists {
                if let Some((orig_pid, orig_name, orig_path, _, _)) = &pending_meta {
                    if orig_pid == &target_project_id {
                        tx.execute(
                            "
                            INSERT INTO projects (id, name, root_path, created_at, updated_at)
                            VALUES (?1, ?2, ?3, ?4, ?4)
                            ON CONFLICT(id) DO UPDATE SET
                                root_path = COALESCE(projects.root_path, excluded.root_path),
                                updated_at = excluded.updated_at
                            ",
                            params![orig_pid, orig_name, orig_path, now],
                        )?;
                    } else {
                        anyhow::bail!("目标项目不存在: {}", target_project_id);
                    }
                } else {
                    anyhow::bail!("目标项目不存在: {}", target_project_id);
                }
            }

            let source_agent = pending_meta
                .as_ref()
                .map(|m| m.3.as_str())
                .unwrap_or("antigravity");
            let conversation_id = pending_meta.as_ref().and_then(|m| m.4.as_deref());

            let existing_cmd_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM commands WHERE project_id = ?1 AND normalized_hash = ?2",
                    params![target_project_id, hash],
                    |row| row.get(0),
                )
                .optional()?;

            let cmd_id = if let Some(id) = existing_cmd_id {
                tx.execute(
                    "
                    UPDATE commands
                    SET seen_count = seen_count + 1,
                        last_seen_at = ?1,
                        summary = CASE
                            WHEN ?2 != '' THEN ?2
                            ELSE summary
                        END,
                        conversation_id = COALESCE(?3, conversation_id)
                    WHERE id = ?4
                    ",
                    params![now, clean_summary, conversation_id, id],
                )?;
                id
            } else {
                let id = Uuid::new_v4().to_string();
                tx.execute(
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
                        target_project_id,
                        normalized,
                        hash,
                        clean_summary,
                        source_agent,
                        conversation_id,
                        now
                    ],
                )?;
                id
            };

            tx.execute(
                "UPDATE projects SET updated_at = ?1 WHERE id = ?2",
                params![now, target_project_id],
            )?;
            saved_ids.push(cmd_id);
        }

        for id in to_delete {
            tx.execute("DELETE FROM pending_captures WHERE id = ?1", params![id])?;
        }

        tx.commit()?;

        let mut records = Vec::with_capacity(saved_ids.len());
        for id in saved_ids {
            if let Some(rec) = self.get_command(&id)? {
                records.push(rec);
            }
        }
        Ok(records)
    }

    pub fn discard_pending_captures(&mut self, ids: &[String]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut deleted = 0usize;
        for id in ids {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                continue;
            }
            deleted += tx.execute("DELETE FROM pending_captures WHERE id = ?1", params![trimmed])?;
        }
        tx.commit()?;
        Ok(deleted)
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

    #[test]
    fn creates_manual_project_and_moves_commands_including_uncategorized() {
        let dir = tempdir().unwrap();
        let proj_dir = dir.path().join("custom-app");
        fs::create_dir_all(&proj_dir).unwrap();

        let mut store = Store::open(&dir.path().join("test.db")).unwrap();
        let manual = store
            .create_project("我的自定义项目", Some(&proj_dir.to_string_lossy()))
            .unwrap();
        assert_eq!(manual.name, "我的自定义项目");
        assert_eq!(manual.command_count, 0);

        // Empty manual project appears in list_projects
        let projects = store.list_projects().unwrap();
        assert!(projects.iter().any(|p| p.id == manual.id && p.name == "我的自定义项目"));

        // Hook capture for the same path preserves manual name
        let resolved = crate::project::resolve_project(&[proj_dir.to_string_lossy().to_string()], None);
        assert_eq!(resolved.id, manual.id);
        let c1 = store
            .upsert_command(&resolved, "pnpm dev", "启动服务", "antigravity", None)
            .unwrap();
        let projects_after = store.list_projects().unwrap();
        assert_eq!(
            projects_after.iter().find(|p| p.id == manual.id).unwrap().name,
            "我的自定义项目"
        );

        // Add commands in uncategorized, including one duplicate command to test merge
        let uncat = ResolvedProject::uncategorized();
        let u1 = store
            .upsert_command(&uncat, "pnpm dev", "", "antigravity", None)
            .unwrap();
        let u2 = store
            .upsert_command(&uncat, "pnpm test", "跑测试", "antigravity", None)
            .unwrap();
        store.toggle_pin(&u1).unwrap();

        // Move both u1 and u2 to manual project
        let moved = store.move_commands(&[u1.clone(), u2.clone()], &manual.id).unwrap();
        assert_eq!(moved, 2);

        let manual_cmds = store.list_commands(Some(&manual.id), None, None).unwrap();
        assert_eq!(manual_cmds.len(), 2);
        let dev_cmd = manual_cmds.iter().find(|c| c.id == c1).unwrap();
        assert_eq!(dev_cmd.seen_count, 2);
        assert!(dev_cmd.pinned);
        assert_eq!(dev_cmd.summary, "启动服务");
        assert!(manual_cmds.iter().any(|c| c.id == u2 && c.command == "pnpm test"));

        // Move pnpm test back to uncategorized
        let moved_back = store
            .move_commands(&[u2.clone()], UNCATEGORIZED_PROJECT_ID)
            .unwrap();
        assert_eq!(moved_back, 1);
        let uncat_cmds = store
            .list_commands(Some(UNCATEGORIZED_PROJECT_ID), None, None)
            .unwrap();
        assert_eq!(uncat_cmds.len(), 1);
        assert_eq!(uncat_cmds[0].id, u2);
    }

    #[test]
    fn deserializes_legacy_settings_with_auto_capture_default_true() {
        let dir = tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();

        let legacy_json = r#"{"hotkey":"Alt+Space","terminalKind":"iterm2","customTerminalTemplate":"","openInNewTab":true,"maxTrayProjects":4,"maxTrayCommandsPerProject":3}"#;
        store
            .conn
            .execute(
                "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)",
                params![legacy_json],
            )
            .unwrap();

        let loaded = store.get_settings().unwrap();
        assert_eq!(loaded.hotkey, "Alt+Space");
        assert!(loaded.open_in_new_tab);
        assert!(loaded.auto_capture_enabled);
    }

    #[test]
    fn adds_manual_command_and_handles_pending_capture_confirmation() {
        let dir = tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("test.db")).unwrap();

        // 1. Manual command in uncategorized
        let manual_rec = store
            .add_manual_command(
                UNCATEGORIZED_PROJECT_ID,
                "docker compose up -d",
                "启动容器",
                true,
            )
            .unwrap();
        assert_eq!(manual_rec.source_agent, "manual");
        assert!(manual_rec.pinned);
        assert_eq!(manual_rec.summary, "启动容器");

        // 2. Pending captures for a brand new project are NOT in projects/commands until confirmed
        let new_proj = ResolvedProject {
            id: "proj_new_demo".to_string(),
            name: "new-demo".to_string(),
            root_path: Some("/Users/dev/new-demo".to_string()),
        };
        let p1 = store
            .enqueue_pending_capture(&new_proj, "pnpm dev", "启动开发", "antigravity", Some("c1"))
            .unwrap()
            .unwrap();
        let p2 = store
            .enqueue_pending_capture(&new_proj, "pnpm test", "运行测试", "antigravity", Some("c1"))
            .unwrap()
            .unwrap();

        assert!(store.has_unprompted_pending_captures().unwrap());
        assert_eq!(store.list_pending_captures().unwrap().len(), 2);
        assert!(!store
            .list_projects()
            .unwrap()
            .iter()
            .any(|p| p.id == new_proj.id));

        // Mark prompted
        store.mark_pending_captures_prompted().unwrap();
        assert!(!store.has_unprompted_pending_captures().unwrap());

        // Confirm only p1 and clear both [p1, p2]
        let saved = store
            .confirm_pending_captures(
                &[ConfirmPendingItem {
                    id: p1.clone(),
                    project_id: new_proj.id.clone(),
                    command: "pnpm dev --port 3000".to_string(),
                    summary: "启动本地服务".to_string(),
                }],
                &[p1, p2],
            )
            .unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].command, "pnpm dev --port 3000");
        assert_eq!(saved[0].summary, "启动本地服务");
        assert!(store.list_pending_captures().unwrap().is_empty());

        // Confirming created the project and saved the command
        let cmds = store
            .list_commands(Some(&new_proj.id), None, None)
            .unwrap();
        assert_eq!(cmds.len(), 1);

        // Already-saved command does not enqueue again
        let dup = store
            .enqueue_pending_capture(
                &new_proj,
                "pnpm dev --port 3000",
                "",
                "antigravity",
                Some("c2"),
            )
            .unwrap();
        assert!(dup.is_none());

        // Discard pending capture leaves commands untouched
        let p3 = store
            .enqueue_pending_capture(&new_proj, "pnpm lint", "检查代码", "antigravity", Some("c3"))
            .unwrap()
            .unwrap();
        assert_eq!(store.discard_pending_captures(&[p3]).unwrap(), 1);
        assert_eq!(
            store
                .list_commands(Some(&new_proj.id), None, None)
                .unwrap()
                .len(),
            1
        );
    }
}
