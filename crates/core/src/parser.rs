use crate::models::ExtractedCommand;

const SHELL_LANGS: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "shell",
    "console",
    "terminal",
    "shellsession",
];

/// Extracts runnable shell commands from Markdown assistant responses.
///
/// Rules:
/// - Only parses fenced code blocks tagged with a recognized shell language (`bash`, `sh`, `zsh`, etc.).
/// - Strips leading `$ ` / `% ` shell prompt prefixes while preserving `$VAR` expansions.
/// - Keeps a code block intact by default; splits by `# comment` sections when the block consists
///   of multiple independent single-line commands grouped by comments.
pub fn extract_commands_from_markdown(markdown: &str) -> Vec<ExtractedCommand> {
    let mut results = Vec::new();
    let lines: Vec<&str> = markdown.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if let Some((fence_char, fence_len, lang)) = parse_fence_open(trimmed) {
            i += 1;
            let mut block_lines = Vec::new();
            while i < lines.len() {
                if is_fence_close(lines[i].trim_start(), fence_char, fence_len) {
                    i += 1;
                    break;
                }
                block_lines.push(lines[i]);
                i += 1;
            }

            if is_shell_lang(&lang) {
                let extracted = parse_shell_block(&block_lines);
                results.extend(extracted);
            }
        } else {
            i += 1;
        }
    }

    results
}

fn parse_fence_open(trimmed: &str) -> Option<(char, usize, String)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let fence_len = trimmed.chars().take_while(|&c| c == first).count();
    if fence_len < 3 {
        return None;
    }
    let rest = trimmed[fence_len..].trim();
    // Backtick fences cannot contain backticks in the info string.
    if first == '`' && rest.contains('`') {
        return None;
    }
    let lang = rest
        .split(|c: char| c.is_whitespace() || c == '{' || c == ',')
        .next()
        .unwrap_or("")
        .to_lowercase();
    Some((first, fence_len, lang))
}

fn is_fence_close(trimmed: &str, fence_char: char, min_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == fence_char).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn is_shell_lang(lang: &str) -> bool {
    SHELL_LANGS.contains(&lang)
}

fn strip_prompt_prefix(line: &str) -> &str {
    let trimmed_start = line.trim_start();
    if let Some(rest) = trimmed_start.strip_prefix("$ ") {
        rest
    } else if let Some(rest) = trimmed_start.strip_prefix("% ") {
        rest
    } else {
        line
    }
}

fn is_comment_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('#') && !trimmed.starts_with("#!")
}

fn clean_comment(line: &str) -> String {
    line.trim().trim_start_matches('#').trim().to_string()
}

fn has_multiline_construct(lines: &[String]) -> bool {
    for line in lines {
        let t = line.trim();
        if t.is_empty() || is_comment_line(t) {
            continue;
        }
        if t.ends_with('\\') || t.ends_with('|') || t.ends_with("&&") || t.ends_with("||") {
            return true;
        }
        if t.contains("<<") {
            return true;
        }
        let first_word = t.split_whitespace().next().unwrap_or("");
        if matches!(
            first_word,
            "if" | "then" | "elif" | "else" | "fi" | "for" | "while" | "until" | "do" | "done" | "case" | "esac" | "function"
        ) {
            return true;
        }
        if t.ends_with('{') || t == "}" {
            return true;
        }
    }
    false
}

fn looks_like_stateful_step(cmd: &str) -> bool {
    let t = cmd.trim();
    // `cd foo` alone or `export X=...` or `VAR=...` sets state for subsequent commands.
    if t.starts_with("cd ") && !t.contains("&&") && !t.contains(';') {
        return true;
    }
    if t.starts_with("export ") {
        return true;
    }
    // Plain variable assignment like FOO=bar (without command following)
    if let Some(eq_idx) = t.find('=') {
        let lhs = &t[..eq_idx];
        if !lhs.is_empty()
            && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !t[eq_idx + 1..].contains(' ')
        {
            return true;
        }
    }
    false
}

#[derive(Debug)]
struct CommentGroup {
    comments: Vec<String>,
    commands: Vec<String>,
}

fn parse_shell_block(raw_lines: &[&str]) -> Vec<ExtractedCommand> {
    let normalized: Vec<String> = raw_lines
        .iter()
        .map(|l| strip_prompt_prefix(l.trim_end()).to_string())
        .collect();

    // Trim leading/trailing empty lines.
    let start = normalized.iter().position(|l| !l.trim().is_empty());
    let end = normalized.iter().rposition(|l| !l.trim().is_empty());
    let (Some(start), Some(end)) = (start, end) else {
        return Vec::new();
    };
    let lines = &normalized[start..=end];

    // Ignore comment-only or shebang-only blocks.
    let has_exec = lines
        .iter()
        .any(|l| !l.trim().is_empty() && !is_comment_line(l) && !l.trim().starts_with("#!"));
    if !has_exec {
        return Vec::new();
    }

    // Attempt comment-section splitting only when there are no multi-line shell constructs.
    if !has_multiline_construct(lines) {
        if let Some(split) = try_split_comment_groups(lines) {
            return split;
        }
    }

    // Default: keep the whole block as one command, hoisting leading comments into summary.
    let mut leading_comments = Vec::new();
    let mut idx = 0;
    while idx < lines.len() {
        let t = lines[idx].trim();
        if t.is_empty() {
            idx += 1;
            continue;
        }
        if is_comment_line(t) {
            let c = clean_comment(t);
            if !c.is_empty() {
                leading_comments.push(c);
            }
            idx += 1;
        } else {
            break;
        }
    }

    let command = lines[idx..].join("\n").trim().to_string();
    if command.is_empty() {
        return Vec::new();
    }

    vec![ExtractedCommand {
        command,
        summary: leading_comments.join(" / "),
    }]
}

fn try_split_comment_groups(lines: &[String]) -> Option<Vec<ExtractedCommand>> {
    let mut groups: Vec<CommentGroup> = Vec::new();
    let mut current = CommentGroup {
        comments: Vec::new(),
        commands: Vec::new(),
    };

    for line in lines {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if is_comment_line(t) {
            if !current.commands.is_empty() {
                groups.push(current);
                current = CommentGroup {
                    comments: Vec::new(),
                    commands: Vec::new(),
                };
            }
            let cleaned = clean_comment(t);
            if !cleaned.is_empty() {
                current.comments.push(cleaned);
            }
        } else {
            current.commands.push(line.trim().to_string());
        }
    }
    if !current.commands.is_empty() {
        groups.push(current);
    }

    // Need at least 2 groups, each with a comment header and a single non-stateful command.
    if groups.len() < 2 {
        return None;
    }

    let all_independent_single_lines = groups.iter().all(|g| {
        !g.comments.is_empty()
            && g.commands.len() == 1
            && !looks_like_stateful_step(&g.commands[0])
    });

    if !all_independent_single_lines {
        return None;
    }

    Some(
        groups
            .into_iter()
            .map(|g| ExtractedCommand {
                command: g.commands.into_iter().next().unwrap_or_default(),
                summary: g.comments.join(" / "),
            })
            .collect(),
    )
}

/// Normalizes a command string for deduplication hashing.
pub fn normalize_command(command: &str) -> String {
    command
        .replace("\r\n", "\n")
        .lines()
        .map(|l| l.trim_end())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_independent_comment_grouped_commands() {
        let md = r#"
你可以按需执行以下命令：

```bash
# 安装依赖
pnpm install

# 启动前端开发服务器
$ pnpm dev

# 运行单元测试
pnpm test
```
"#;
        let cmds = extract_commands_from_markdown(md);
        assert_eq!(cmds.len(), 3);
        assert_eq!(cmds[0].summary, "安装依赖");
        assert_eq!(cmds[0].command, "pnpm install");
        assert_eq!(cmds[1].summary, "启动前端开发服务器");
        assert_eq!(cmds[1].command, "pnpm dev");
        assert_eq!(cmds[2].summary, "运行单元测试");
        assert_eq!(cmds[2].command, "pnpm test");
    }

    #[test]
    fn keeps_stateful_or_multiline_blocks_intact() {
        let md = r#"
```sh
# 进入目录并构建
cd frontend
npm run build
```

```zsh
# 循环检查
for f in *.log; do
  echo "$f"
done
```
"#;
        let cmds = extract_commands_from_markdown(md);
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0].summary, "进入目录并构建");
        assert_eq!(cmds[0].command, "cd frontend\nnpm run build");
        assert_eq!(cmds[1].summary, "循环检查");
        assert!(cmds[1].command.contains("for f in *.log; do"));
    }

    #[test]
    fn ignores_non_shell_and_untagged_blocks() {
        let md = r#"
```
plain output log
```

```json
{"hello": "world"}
```

```bash
# 只保留这条
cargo test
```
"#;
        let cmds = extract_commands_from_markdown(md);
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].command, "cargo test");
        assert_eq!(cmds[0].summary, "只保留这条");
    }

    #[test]
    fn preserves_env_var_dollar_prefix() {
        let md = "```bash\n$HOME/bin/run --flag\n```";
        let cmds = extract_commands_from_markdown(md);
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].command, "$HOME/bin/run --flag");
    }
}
