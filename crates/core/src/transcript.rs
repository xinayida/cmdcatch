use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;

use anyhow::Result;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct TranscriptDelta {
    pub assistant_texts: Vec<String>,
    pub new_offset: u64,
}

/// Incrementally reads newly appended lines from an Antigravity `transcript.jsonl` file
/// starting at `byte_offset`, extracting only assistant text responses.
pub fn read_transcript_delta(path: &Path, byte_offset: u64) -> Result<TranscriptDelta> {
    if !path.exists() {
        return Ok(TranscriptDelta {
            assistant_texts: Vec::new(),
            new_offset: byte_offset,
        });
    }

    let file = File::open(path)?;
    let file_len = file.metadata()?.len();

    // If file was truncated/rotated, start from 0.
    let effective_offset = if byte_offset > file_len { 0 } else { byte_offset };

    let mut reader = BufReader::new(file);
    reader.seek(SeekFrom::Start(effective_offset))?;

    let mut assistant_texts = Vec::new();
    let mut current_offset = effective_offset;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line)?;
        if bytes_read == 0 {
            break;
        }
        current_offset += bytes_read as u64;

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            extract_assistant_text_from_entry(&val, &mut assistant_texts);
        }
    }

    Ok(TranscriptDelta {
        assistant_texts,
        new_offset: current_offset,
    })
}

/// Extracts assistant response markdown from various Antigravity / generic JSONL transcript shapes.
/// Intentionally skips user messages and tool call payloads so only AI text replies are parsed.
fn extract_assistant_text_from_entry(val: &Value, out: &mut Vec<String>) {
    // Shape 1: Antigravity Cortex step with `plannerResponse.response` or `plannerResponse.modifiedResponse`
    if let Some(pr) = val.get("plannerResponse").or_else(|| val.get("planner_response")) {
        if let Some(text) = pr
            .get("modifiedResponse")
            .or_else(|| pr.get("modified_response"))
            .or_else(|| pr.get("response"))
            .and_then(Value::as_str)
        {
            if !text.trim().is_empty() {
                out.push(text.to_string());
                return;
            }
        }
    }

    // Shape 2: Antigravity step with `notifyUser.Message` / `notify_user.message`
    if let Some(nu) = val.get("notifyUser").or_else(|| val.get("notify_user")) {
        if let Some(text) = nu
            .get("Message")
            .or_else(|| nu.get("message"))
            .and_then(Value::as_str)
        {
            if !text.trim().is_empty() {
                out.push(text.to_string());
                return;
            }
        }
    }

    // Shape 3: OpenAI / Claude / generic transcript entry `{ "role": "assistant", "content": ... }`
    let role = val
        .get("role")
        .or_else(|| val.get("message").and_then(|m| m.get("role")))
        .and_then(Value::as_str);

    if matches!(role, Some("assistant") | Some("model")) {
        let content = val
            .get("content")
            .or_else(|| val.get("message").and_then(|m| m.get("content")));

        if let Some(c) = content {
            collect_text_content(c, out);
            return;
        }
    }

    // Shape 4: Typed entry `{ "type": "assistant", "text": "..." }` or `{ "type": "CORTEX_STEP_TYPE_PLANNER_RESPONSE", ... }`
    if let Some(entry_type) = val.get("type").and_then(Value::as_str) {
        let lower = entry_type.to_lowercase();
        if lower.contains("assistant") || lower.contains("planner_response") || lower.contains("model") {
            if let Some(text) = val
                .get("text")
                .or_else(|| val.get("response"))
                .and_then(Value::as_str)
            {
                if !text.trim().is_empty() {
                    out.push(text.to_string());
                }
            } else if let Some(c) = val.get("content") {
                collect_text_content(c, out);
            }
        }
    }
}

fn collect_text_content(content: &Value, out: &mut Vec<String>) {
    match content {
        Value::String(s) => {
            if !s.trim().is_empty() {
                out.push(s.clone());
            }
        }
        Value::Array(parts) => {
            for part in parts {
                // Only collect plain text parts, never tool_use / tool_result blocks.
                let part_type = part.get("type").and_then(Value::as_str);
                if matches!(part_type, None | Some("text") | Some("output_text")) {
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        if !t.trim().is_empty() {
                            out.push(t.to_string());
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn reads_incrementally_and_skips_user_messages() {
        let mut f = NamedTempFile::new().unwrap();
        writeln!(f, r#"{{"role":"user","content":"```bash\nrm -rf /\n```"}}"#).unwrap();
        writeln!(
            f,
            r#"{{"plannerResponse":{{"response":"你可以运行：\n```bash\n# 启动服务\nnpm run dev\n```"}}}}"#
        )
        .unwrap();
        f.flush().unwrap();

        let delta1 = read_transcript_delta(f.path(), 0).unwrap();
        assert_eq!(delta1.assistant_texts.len(), 1);
        assert!(delta1.assistant_texts[0].contains("npm run dev"));

        // Second read with saved offset yields no duplicates.
        let delta2 = read_transcript_delta(f.path(), delta1.new_offset).unwrap();
        assert!(delta2.assistant_texts.is_empty());

        // Appending a new assistant turn yields only the new reply.
        writeln!(
            f,
            r#"{{"role":"assistant","content":[{{"type":"text","text":"```zsh\ncargo test\n```"}}]}}"#
        )
        .unwrap();
        f.flush().unwrap();

        let delta3 = read_transcript_delta(f.path(), delta2.new_offset).unwrap();
        assert_eq!(delta3.assistant_texts.len(), 1);
        assert!(delta3.assistant_texts[0].contains("cargo test"));
    }
}
