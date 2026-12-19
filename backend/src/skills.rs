use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub const CLANK_SKILL_MD: &str = include_str!("../../.agents/skills/clank/SKILL.md");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillsResponse {
    pub skills: Vec<SkillInfo>,
    pub workspace_dir: Option<String>,
}

/// Built-in Clankers `/clank` skill injected into every chat across all repos/agents.
pub fn builtin_clank_skill() -> SkillInfo {
    SkillInfo {
        name: "clank".to_string(),
        description: "Explicitly launch a multi-provider Clank (Claude subscription + Antigravity Gemini 4) with cross-family review — only runs when invoked with /clank.".to_string(),
        argument_hint: Some("<goal, issue, or task>".to_string()),
        source: "builtin".to_string(),
        path: None,
    }
}

/// Ensure built-in Clankers skills (such as `/clank`) are always included without duplicating.
pub fn merge_builtin_skills(mut skills: Vec<SkillInfo>) -> Vec<SkillInfo> {
    let has_clank = skills
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case("clank"));
    if !has_clank {
        skills.push(builtin_clank_skill());
    }
    skills
}

/// Returns true if the user message explicitly invokes `/clank` as a slash command
/// at the start of the message or start of a line (ignoring leading whitespace).
/// Mid-sentence mentions like `"the /clank skill"` or `"don't run /clank"` do NOT match.
pub fn invokes_clank_skill(text: &str) -> bool {
    const NEEDLE: &[u8] = b"/clank";
    for line in text.lines() {
        let trimmed = line.trim_start();
        let bytes = trimmed.as_bytes();
        if bytes.len() >= NEEDLE.len() && bytes[..NEEDLE.len()].eq_ignore_ascii_case(NEEDLE) {
            let after_idx = NEEDLE.len();
            let after_ok = after_idx == bytes.len()
                || bytes[after_idx].is_ascii_whitespace()
                || matches!(bytes[after_idx], b':' | b',' | b'.' | b'!' | b'?' | b')');
            if after_ok {
                return true;
            }
        }
    }
    false
}

/// Strip YAML frontmatter and wrap the `/clank` skill body for runtime prompt injection.
pub fn build_clank_injection_block(chat_id: &str) -> String {
    let body = strip_frontmatter(CLANK_SKILL_MD).trim();
    format!(
        "<clank_skill active_chat_id=\"{chat_id}\">\n\
         The user invoked Clankers' built-in `/clank` skill. Follow these instructions.\n\
         When calling `clankers clank init`, pass `--chat {chat_id}` so the clank links to this chat.\n\n\
         {body}\n\
         </clank_skill>"
    )
}

fn strip_frontmatter(md: &str) -> &str {
    let trimmed = md.trim_start();
    if let Some(rest) = trimmed.strip_prefix("---") {
        if let Some(end_idx) = rest.find("\n---") {
            let after = &rest[end_idx + 4..];
            return after.trim_start_matches(['\r', '\n']);
        }
    }
    md
}

/// Parse an ACP `session/update` payload with `sessionUpdate: "available_commands_update"`.
pub fn parse_available_commands(update: &Value) -> Vec<SkillInfo> {
    let Some(arr) = update.get("availableCommands").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(arr.len());

    for item in arr {
        let Some(raw_name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let name = raw_name.trim().trim_start_matches('/');
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }

        let description = item
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();

        let argument_hint = item
            .pointer("/input/hint")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        out.push(SkillInfo {
            name: name.to_string(),
            description,
            argument_hint,
            source: "acp".to_string(),
            path: None,
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_and_deduplicates_acp_available_commands() {
        let update = json!({
            "sessionUpdate": "available_commands_update",
            "availableCommands": [
                {
                    "name": "plan",
                    "description": "Plan carefully before executing a task."
                },
                {
                    "name": "/ask-team",
                    "description": "Ask the team for input.",
                    "input": { "hint": "<issue> [topic]" }
                },
                {
                    "name": "browser",
                    "description": "Invoke a browser agent for web tasks."
                },
                {
                    "name": "Browser",
                    "description": "Duplicate entry should be deduplicated."
                },
                {
                    "name": "   ",
                    "description": "Blank names are skipped."
                }
            ]
        });

        let parsed = parse_available_commands(&update);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].name, "plan");
        assert_eq!(parsed[0].description, "Plan carefully before executing a task.");
        assert_eq!(parsed[0].argument_hint, None);
        assert_eq!(parsed[0].source, "acp");

        assert_eq!(parsed[1].name, "ask-team");
        assert_eq!(parsed[1].argument_hint.as_deref(), Some("<issue> [topic]"));

        assert_eq!(parsed[2].name, "browser");
        assert_eq!(parsed[2].description, "Invoke a browser agent for web tasks.");
    }

    #[test]
    fn merges_builtin_clank_skill_without_duplicates() {
        let merged = merge_builtin_skills(vec![]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "clank");
        assert_eq!(merged[0].source, "builtin");

        let merged_again = merge_builtin_skills(merged);
        assert_eq!(merged_again.len(), 1);
    }

    #[test]
    fn detects_clank_slash_invocation_accurately() {
        assert!(invokes_clank_skill("/clank build the swarm UI"));
        assert!(invokes_clank_skill("  /clank build the swarm UI"));
        assert!(invokes_clank_skill("context line\n/clank on CA-123"));
        assert!(invokes_clank_skill("/CLANK"));
        // Mid-sentence mentions (e.g. discussing `/clank` or quoted answers) must NOT auto-invoke
        assert!(!invokes_clank_skill("please explain the /clank skill"));
        assert!(!invokes_clank_skill("don't run /clank automatically"));
        assert!(!invokes_clank_skill("1. Guard the /clank skill metadata"));
        assert!(!invokes_clank_skill("look at .agents/skills/clank/SKILL.md"));
        assert!(!invokes_clank_skill("/clankers status"));
        assert!(!invokes_clank_skill("normal message"));
    }

    #[test]
    fn builds_clank_injection_block_without_frontmatter() {
        let block = build_clank_injection_block("chat-99");
        assert!(block.contains("active_chat_id=\"chat-99\""));
        assert!(block.contains("clankers clank init"));
        assert!(!block.contains("argument-hint:"));
    }
}
