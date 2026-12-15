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
/// - Uses leading `# comment` lines inside the block as summary when present; otherwise falls back
///   to the markdown prose/heading immediately preceding the fenced code block.
pub fn extract_commands_from_markdown(markdown: &str) -> Vec<ExtractedCommand> {
    let mut results = Vec::new();
    let lines: Vec<&str> = markdown.lines().collect();
    let mut i = 0;
    let mut last_fence_end_idx = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if let Some((fence_char, fence_len, lang)) = parse_fence_open(trimmed) {
            let open_idx = i;
            let preceding_summary =
                extract_preceding_summary(&lines, open_idx, last_fence_end_idx);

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
            last_fence_end_idx = i;

            if is_shell_lang(&lang) {
                let extracted = parse_shell_block(&block_lines, &preceding_summary);
                results.extend(extracted);
            }
        } else {
            i += 1;
        }
    }

    results
}

fn is_thematic_break(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    let ch = bytes[0];
    if ch != b'-' && ch != b'*' && ch != b'_' {
        return false;
    }
    trimmed.chars().filter(|&c| !c.is_whitespace()).all(|c| c as u8 == ch)
        && trimmed.chars().filter(|&c| !c.is_whitespace()).count() >= 3
}

fn is_heading_or_list_start(trimmed: &str) -> bool {
    if trimmed.starts_with('#') {
        return true;
    }
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    // Ordered list marker like `1. ` or `12) `
    let digits_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len > 0 {
        let rest = &trimmed[digits_len..];
        if rest.starts_with(". ") || rest.starts_with(") ") {
            return true;
        }
    }
    false
}

fn strip_markdown_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut idx = 0;

    while idx < chars.len() {
        if chars[idx] == '[' {
            if let Some(close_bracket) = chars[idx + 1..].iter().position(|&c| c == ']') {
                let close_idx = idx + 1 + close_bracket;
                if close_idx + 1 < chars.len() && chars[close_idx + 1] == '(' {
                    if let Some(close_paren) = chars[close_idx + 2..].iter().position(|&c| c == ')') {
                        let label: String = chars[idx + 1..close_idx].iter().collect();
                        out.push_str(&label);
                        idx = close_idx + 2 + close_paren + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[idx]);
        idx += 1;
    }

    out
}

fn clean_markdown_line(line: &str) -> String {
    let mut s = line.trim();

    // Strip leading blockquote markers (`> `).
    while let Some(rest) = s.strip_prefix('>') {
        s = rest.trim_start();
    }

    // Strip heading markers (`### `).
    let hash_count = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hash_count) && s[hash_count..].starts_with(' ') {
        s = s[hash_count..].trim_start();
    }

    // Strip list item markers (`- `, `* `, `+ `, `1. `, `1) `).
    if let Some(rest) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
    {
        s = rest.trim_start();
    } else {
        let digits_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 {
            let rest = &s[digits_len..];
            if let Some(after) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
                s = after.trim_start();
            }
        }
    }

    let no_links = strip_markdown_links(s);
    let cleaned = no_links
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");

    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(|c| c == ':' || c == '：')
        .trim()
        .to_string()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

fn extract_preceding_summary(lines: &[&str], open_idx: usize, min_idx: usize) -> String {
    if open_idx <= min_idx {
        return String::new();
    }

    // Skip blank lines immediately above the opening fence.
    let mut cursor = open_idx;
    while cursor > min_idx && lines[cursor - 1].trim().is_empty() {
        cursor -= 1;
    }
    if cursor <= min_idx {
        return String::new();
    }

    let mut raw_block = Vec::new();
    while cursor > min_idx {
        let line = lines[cursor - 1].trim();
        if line.is_empty() || is_thematic_break(line) {
            break;
        }
        // Avoid pulling in markdown tables above a code block.
        if line.starts_with('|') && line.ends_with('|') {
            break;
        }
        raw_block.push(lines[cursor - 1]);
        cursor -= 1;

        if is_heading_or_list_start(line) {
            break;
        }
    }

    raw_block.reverse();
    let cleaned_lines: Vec<String> = raw_block
        .into_iter()
        .map(clean_markdown_line)
        .filter(|s| !s.is_empty())
        .collect();

    if cleaned_lines.is_empty() {
        return String::new();
    }

    if cleaned_lines.len() == 1 {
        return truncate_chars(&cleaned_lines[0], 100);
    }

    let last = &cleaned_lines[cleaned_lines.len() - 1];
    let prev = &cleaned_lines[cleaned_lines.len() - 2];

    if cleaned_lines.len() == 2 || last.chars().count() <= 12 {
        let sep = if prev.ends_with(|c| matches!(c, '。' | '.' | '！' | '!' | '？' | '?')) {
            " "
        } else {
            "："
        };
        let combined = format!("{}{}{}", prev, sep, last);
        if combined.chars().count() <= 100 {
            return combined;
        }
    }

    truncate_chars(last, 100)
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

fn parse_shell_block(raw_lines: &[&str], preceding_summary: &str) -> Vec<ExtractedCommand> {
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

    let summary = if leading_comments.is_empty() {
        preceding_summary.to_string()
    } else {
        leading_comments.join(" / ")
    };

    vec![ExtractedCommand { command, summary }]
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
        assert_eq!(cmds[0].summary, "");
    }

    #[test]
    fn extracts_preceding_markdown_context_when_no_inline_comment() {
        let md = r#"
### 日常查看执行结果的 4 种方式

1. **看运行日志（含完整日报）**
   直接打开 [cron_ledgerslim.log](file:///Users/dev/cron.log)，或在终端实时跟踪：
   ```bash
   tail -f ~/.gemini/logs/backlinks/cron_ledgerslim.log
   ```

2. **看任务是否在运行 / 上次退出码**
   ```bash
   launchctl list | grep com.auto-backlink.ledgerslim
   ```

```bash
echo "no description between two blocks"
```

### 运行单元测试

```zsh
cargo test
```
"#;
        let cmds = extract_commands_from_markdown(md);
        assert_eq!(cmds.len(), 4);
        assert_eq!(
            cmds[0].summary,
            "看运行日志（含完整日报）：直接打开 cron_ledgerslim.log，或在终端实时跟踪"
        );
        assert_eq!(cmds[1].summary, "看任务是否在运行 / 上次退出码");
        assert_eq!(cmds[2].summary, "");
        assert_eq!(cmds[3].summary, "运行单元测试");
    }
}
