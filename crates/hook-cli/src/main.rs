use std::io::{self, Read};
use std::path::{Path, PathBuf};

use anyhow::Result;
use cmdcatch_core::adapter::{AgentAdapter, AntigravityAdapter};
use cmdcatch_core::db::Store;
use cmdcatch_core::parser::extract_commands_from_markdown;
use cmdcatch_core::project::resolve_project;
use cmdcatch_core::transcript::read_transcript_delta;

fn main() {
    // Antigravity hooks run synchronously on the agent loop; always fail open
    // and emit a valid Stop hook response so we never block or break the agent.
    if let Err(err) = run_cli() {
        eprintln!("[cmdcatch-hook] warning: {err:#}");
    }
    println!(r#"{{"decision":"allow"}}"#);
}

fn run_cli() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut agent = "antigravity".to_string();
    let mut db_override: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--agent" if i + 1 < args.len() => {
                agent = args[i + 1].clone();
                i += 2;
            }
            "--db" if i + 1 < args.len() => {
                db_override = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    let mut stdin_buf = String::new();
    io::stdin().read_to_string(&mut stdin_buf)?;
    if stdin_buf.trim().is_empty() {
        return Ok(());
    }

    let store = match db_override {
        Some(path) => Store::open(&path)?,
        None => Store::open_default()?,
    };

    process_hook_payload(&store, &agent, &stdin_buf)?;
    Ok(())
}

/// Processes a single hook stdin payload: reads incremental assistant replies from the
/// transcript, extracts shell code blocks, and queues them for user confirmation when
/// auto-capture is enabled.
pub fn process_hook_payload(store: &Store, agent: &str, stdin_json: &str) -> Result<usize> {
    let event = match agent {
        "antigravity" => AntigravityAdapter::new().parse_hook_stdin(stdin_json)?,
        other => anyhow::bail!("unsupported agent: {}", other),
    };

    let Some(transcript_path_str) = event
        .transcript_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(0);
    };

    let transcript_path = Path::new(transcript_path_str);
    let cursor_key = if event.conversation_id.trim().is_empty() {
        transcript_path_str
    } else {
        event.conversation_id.as_str()
    };

    let settings = store.get_settings()?;
    let prev_offset = store.get_cursor(cursor_key)?;
    let delta = read_transcript_delta(transcript_path, prev_offset)?;

    if !settings.auto_capture_enabled {
        if delta.new_offset != prev_offset {
            store.set_cursor(cursor_key, transcript_path_str, delta.new_offset)?;
        }
        return Ok(0);
    }

    let project = resolve_project(&event.workspace_paths, event.cwd.as_deref());

    let mut captured = 0usize;
    for reply_markdown in &delta.assistant_texts {
        let commands = extract_commands_from_markdown(reply_markdown);
        for item in commands {
            if store
                .enqueue_pending_capture(
                    &project,
                    &item.command,
                    &item.summary,
                    &event.agent,
                    Some(cursor_key),
                )?
                .is_some()
            {
                captured += 1;
            }
        }
    }

    if delta.new_offset != prev_offset {
        store.set_cursor(cursor_key, transcript_path_str, delta.new_offset)?;
    }

    Ok(captured)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmdcatch_core::models::{AppSettings, ConfirmPendingItem};
    use std::fs;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn end_to_end_antigravity_stop_hook_capture() {
        let dir = tempdir().unwrap();
        let project_dir = dir.path().join("demo-webapp");
        fs::create_dir_all(&project_dir).unwrap();

        let transcript = dir.path().join("transcript.jsonl");
        let mut f = fs::File::create(&transcript).unwrap();
        writeln!(
            f,
            r#"{{"plannerResponse":{{"response":"执行下面命令启动与测试：\n```bash\n# 启动开发服务\npnpm dev\n\n# 运行测试\npnpm test\n```"}}}}"#
        )
        .unwrap();
        f.flush().unwrap();

        let db_path = dir.path().join("cmdcatch.db");
        let mut store = Store::open(&db_path).unwrap();

        let payload = serde_json::json!({
            "conversationId": "conv-123",
            "workspacePaths": [project_dir.to_string_lossy()],
            "transcriptPath": transcript.to_string_lossy(),
            "cwd": project_dir.to_string_lossy(),
            "lastUserInput": "怎么启动这个项目？",
            "hookEventName": "Stop",
            "terminationReason": "NO_TOOL_CALL"
        })
        .to_string();

        let count1 = process_hook_payload(&store, "antigravity", &payload).unwrap();
        assert_eq!(count1, 2);

        // Before user confirmation, commands are in pending_captures and NOT yet saved in commands.
        assert!(store.list_commands(None, None, None).unwrap().is_empty());
        let pending = store.list_pending_captures().unwrap();
        assert_eq!(pending.len(), 2);
        assert!(pending
            .iter()
            .any(|p| p.command == "pnpm dev" && p.summary == "启动开发服务"));
        assert!(pending
            .iter()
            .any(|p| p.command == "pnpm test" && p.summary == "运行测试"));

        // Confirm saving both pending captures.
        let confirm_items: Vec<ConfirmPendingItem> = pending
            .iter()
            .map(|p| ConfirmPendingItem {
                id: p.id.clone(),
                project_id: p.project_id.clone(),
                command: p.command.clone(),
                summary: p.summary.clone(),
            })
            .collect();
        let clear_ids: Vec<String> = pending.iter().map(|p| p.id.clone()).collect();
        store
            .confirm_pending_captures(&confirm_items, &clear_ids)
            .unwrap();

        // Re-running Stop hook without new transcript lines captures 0 duplicates.
        let count2 = process_hook_payload(&store, "antigravity", &payload).unwrap();
        assert_eq!(count2, 0);

        let projects = store.list_projects().unwrap();
        let proj = projects.iter().find(|p| p.name == "demo-webapp").unwrap();
        assert_eq!(proj.command_count, 2);

        let cmds = store.list_commands(Some(&proj.id), None, None).unwrap();
        assert_eq!(cmds.len(), 2);
        assert!(cmds.iter().any(|c| c.command == "pnpm dev" && c.summary == "启动开发服务"));
        assert!(cmds.iter().any(|c| c.command == "pnpm test" && c.summary == "运行测试"));
    }

    #[test]
    fn uses_preceding_text_instead_of_last_user_input() {
        let dir = tempdir().unwrap();
        let project_dir = dir.path().join("demo-app");
        fs::create_dir_all(&project_dir).unwrap();

        let transcript = dir.path().join("transcript.jsonl");
        let mut f = fs::File::create(&transcript).unwrap();
        writeln!(
            f,
            r#"{{"plannerResponse":{{"response":"1. **查看实时日志**\n```bash\ntail -f app.log\n```\n\n```bash\necho bare\n```"}}}}"#
        )
        .unwrap();
        f.flush().unwrap();

        let db_path = dir.path().join("cmdcatch.db");
        let store = Store::open(&db_path).unwrap();

        let payload = serde_json::json!({
            "conversationId": "conv-456",
            "workspacePaths": [project_dir.to_string_lossy()],
            "transcriptPath": transcript.to_string_lossy(),
            "cwd": project_dir.to_string_lossy(),
            "lastUserInput": "我已经手动执行了，要如何看执行结果？",
            "hookEventName": "Stop"
        })
        .to_string();

        let captured = process_hook_payload(&store, "antigravity", &payload).unwrap();
        assert_eq!(captured, 2);

        let pending = store.list_pending_captures().unwrap();
        let tail_cmd = pending.iter().find(|c| c.command == "tail -f app.log").unwrap();
        assert_eq!(tail_cmd.summary, "查看实时日志");

        let bare_cmd = pending.iter().find(|c| c.command == "echo bare").unwrap();
        assert_eq!(bare_cmd.summary, "");
    }

    #[test]
    fn skips_capture_when_auto_capture_disabled() {
        let dir = tempdir().unwrap();
        let project_dir = dir.path().join("paused-app");
        fs::create_dir_all(&project_dir).unwrap();

        let transcript = dir.path().join("transcript.jsonl");
        let mut f = fs::File::create(&transcript).unwrap();
        writeln!(
            f,
            r#"{{"plannerResponse":{{"response":"```bash\npnpm build\n```"}}}}"#
        )
        .unwrap();
        f.flush().unwrap();

        let db_path = dir.path().join("cmdcatch.db");
        let store = Store::open(&db_path).unwrap();
        store
            .save_settings(&AppSettings {
                auto_capture_enabled: false,
                ..AppSettings::default()
            })
            .unwrap();

        let payload = serde_json::json!({
            "conversationId": "conv-789",
            "workspacePaths": [project_dir.to_string_lossy()],
            "transcriptPath": transcript.to_string_lossy(),
            "cwd": project_dir.to_string_lossy(),
            "hookEventName": "Stop"
        })
        .to_string();

        let captured = process_hook_payload(&store, "antigravity", &payload).unwrap();
        assert_eq!(captured, 0);
        assert!(store.list_pending_captures().unwrap().is_empty());
        assert!(store.list_commands(None, None, None).unwrap().is_empty());

        // Re-enabling does not retroactively capture old messages that arrived while disabled.
        store.save_settings(&AppSettings::default()).unwrap();
        let captured_after = process_hook_payload(&store, "antigravity", &payload).unwrap();
        assert_eq!(captured_after, 0);
    }
}
