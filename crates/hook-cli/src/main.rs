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
/// transcript, extracts shell code blocks, and stores them under the resolved project.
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

    let prev_offset = store.get_cursor(cursor_key)?;
    let delta = read_transcript_delta(transcript_path, prev_offset)?;

    let project = resolve_project(&event.workspace_paths, event.cwd.as_deref());
    let fallback_summary = event
        .last_user_input
        .as_deref()
        .map(|s| truncate_summary(s, 72))
        .unwrap_or_default();

    let mut captured = 0usize;
    for reply_markdown in &delta.assistant_texts {
        let commands = extract_commands_from_markdown(reply_markdown);
        for item in commands {
            let summary = if item.summary.is_empty() {
                fallback_summary.as_str()
            } else {
                item.summary.as_str()
            };
            store.upsert_command(
                &project,
                &item.command,
                summary,
                &event.agent,
                Some(cursor_key),
            )?;
            captured += 1;
        }
    }

    if delta.new_offset != prev_offset {
        store.set_cursor(cursor_key, transcript_path_str, delta.new_offset)?;
    }

    Ok(captured)
}

fn truncate_summary(input: &str, max_chars: usize) -> String {
    let single_line = input.lines().next().unwrap_or("").trim();
    if single_line.chars().count() <= max_chars {
        single_line.to_string()
    } else {
        let mut s: String = single_line.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let store = Store::open(&db_path).unwrap();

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
}
