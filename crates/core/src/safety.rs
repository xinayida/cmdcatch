use std::sync::OnceLock;

use regex::Regex;

use crate::models::SafetyWarning;

struct RiskRule {
    pattern: &'static str,
    label: &'static str,
}

const HIGH_RISK_RULES: &[RiskRule] = &[
    RiskRule {
        pattern: r"(?i)(^|[;&|\s])rm\s+[^\n]*(-[a-zA-Z]*r[a-zA-Z]*f|-[a-zA-Z]*f[a-zA-Z]*r|--force\b.*--recursive|--recursive\b.*--force)",
        label: "包含强制递归删除 (rm -rf)",
    },
    RiskRule {
        pattern: r"(?i)(^|[;&|\s])git\s+push\b[^\n]*(\s-f(\s|$)|\s--force(\s|$)|\s--force-with-lease(\s|$))",
        label: "包含强制推送 (git push --force)",
    },
    RiskRule {
        pattern: r"(?i)(^|[;&|\s])git\s+reset\s+--hard\b",
        label: "包含硬重置 (git reset --hard)",
    },
    RiskRule {
        pattern: r"(?i)(^|[;&|\s])git\s+clean\s+[^\n]*-[a-zA-Z]*f",
        label: "包含强制清理工作区 (git clean -f)",
    },
    RiskRule {
        pattern: r"(?i)(^|[;&|\s])sudo\s+",
        label: "包含提权命令 (sudo)",
    },
    RiskRule {
        pattern: r"(?i)\b(drop\s+(database|table|schema)|truncate\s+table)\b",
        label: "包含高危数据库删除操作 (DROP/TRUNCATE)",
    },
    RiskRule {
        pattern: r"(?i)(^|[;&|\s])(mkfs(\.[a-z0-9]+)?|dd\s+if=|shutdown\b|reboot\b|diskutil\s+erase)",
        label: "包含高危系统/磁盘操作",
    },
    RiskRule {
        pattern: r"(?i)\b(curl|wget)\b[^\n|]*\|\s*(sudo\s+)?(ba|z)?sh\b",
        label: "包含管道直接执行远程脚本 (curl/wget | sh)",
    },
    RiskRule {
        pattern: r"(?i)(^|[;&|\s])chmod\s+-R\s+777\b",
        label: "包含递归开放全部权限 (chmod -R 777)",
    },
];

const PLACEHOLDER_RULES: &[RiskRule] = &[
    // Matches <placeholder> tokens while avoiding shell redirections like `<<EOF`, `<<<`, or `< file.txt`.
    RiskRule {
        pattern: r"(^|[\s=:/'\x22])<([A-Za-z][A-Za-z0-9_.\-]{1,40})>",
        label: "包含待替换占位符 (<...>)",
    },
    RiskRule {
        pattern: r"\b(YOUR_[A-Z0-9_]+|REPLACE_ME|CHANGE_ME|<your[_-][^>]+>)\b",
        label: "包含待替换示例值 (YOUR_... / REPLACE_ME)",
    },
    RiskRule {
        pattern: r"\{\{\s*[A-Za-z0-9_.\-]+\s*\}\}",
        label: "包含模板占位符 ({{...}})",
    },
];

fn compiled_high_risk() -> &'static Vec<(Regex, &'static str)> {
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    RULES.get_or_init(|| {
        HIGH_RISK_RULES
            .iter()
            .map(|r| (Regex::new(r.pattern).expect("valid high-risk regex"), r.label))
            .collect()
    })
}

fn compiled_placeholders() -> &'static Vec<(Regex, &'static str)> {
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    RULES.get_or_init(|| {
        PLACEHOLDER_RULES
            .iter()
            .map(|r| (Regex::new(r.pattern).expect("valid placeholder regex"), r.label))
            .collect()
    })
}

/// Inspects a shell command for destructive operations or unreplaced placeholders.
pub fn inspect_command(command: &str) -> Option<SafetyWarning> {
    let mut reasons = Vec::new();
    let mut has_high_risk = false;
    let mut has_placeholder = false;

    for (regex, label) in compiled_high_risk() {
        if regex.is_match(command) {
            has_high_risk = true;
            if !reasons.iter().any(|r| r == label) {
                reasons.push((*label).to_string());
            }
        }
    }

    for (regex, label) in compiled_placeholders() {
        if regex.is_match(command) {
            has_placeholder = true;
            if !reasons.iter().any(|r| r == label) {
                reasons.push((*label).to_string());
            }
        }
    }

    if has_high_risk || has_placeholder {
        Some(SafetyWarning {
            has_high_risk,
            has_placeholder,
            reasons,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_high_risk_commands() {
        let w = inspect_command("rm -rf ./build").unwrap();
        assert!(w.has_high_risk);
        assert!(!w.has_placeholder);

        let w2 = inspect_command("git push origin main -f").unwrap();
        assert!(w2.has_high_risk);

        let w3 = inspect_command("curl -fsSL https://example.com/install.sh | bash").unwrap();
        assert!(w3.has_high_risk);
    }

    #[test]
    fn detects_placeholders_without_false_positive_redirections() {
        let w = inspect_command("git checkout -b <branch-name>").unwrap();
        assert!(w.has_placeholder);
        assert!(!w.has_high_risk);

        let w2 = inspect_command("export OPENAI_API_KEY=YOUR_API_KEY").unwrap();
        assert!(w2.has_placeholder);

        let w3 = inspect_command("kubectl logs {{pod_name}}").unwrap();
        assert!(w3.has_placeholder);

        // Normal shell redirections should NOT trigger placeholder warning.
        assert!(inspect_command("cat < input.txt").is_none());
        assert!(inspect_command("cat <<EOF\nhello\nEOF").is_none());
        assert!(inspect_command("npm run dev").is_none());
    }
}
