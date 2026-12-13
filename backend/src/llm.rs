use crate::integrations;
use crate::models::{AppSettings, ChatMessage, Project};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;

const MAX_HISTORY_TURNS: usize = 24;
const MAX_HISTORY_MESSAGE_CHARS: usize = 6_000;

pub fn is_claude_model_id(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    m.starts_with("claude") || matches!(m.as_str(), "opus" | "sonnet" | "haiku")
}

pub fn resolve_provider_and_model(
    requested: Option<&str>,
    settings: &AppSettings,
) -> (&'static str, String) {
    if let Some(m) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        if is_claude_model_id(m) {
            return ("claude_code", m.to_string());
        }
        return ("antigravity", m.to_string());
    }
    let fallback = settings.antigravity_model.trim();
    if fallback.is_empty() {
        ("antigravity", "neon".to_string())
    } else if is_claude_model_id(fallback) {
        ("claude_code", fallback.to_string())
    } else {
        ("antigravity", fallback.to_string())
    }
}

pub fn truncate_middle_chars(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let head_len = (max_chars * 3) / 5;
    let tail_len = max_chars.saturating_sub(head_len);
    let head: String = text.chars().take(head_len).collect();
    let tail: String = text
        .chars()
        .skip(total.saturating_sub(tail_len))
        .collect();
    let omitted = total.saturating_sub(head_len + tail_len);
    format!("{head}\n... [{omitted} chars omitted] ...\n{tail}")
}

fn format_message_with_attachments(m: &ChatMessage, attachments_dir: &Path) -> String {
    let body = m.content.trim();
    if m.attachments.is_empty() {
        return body.to_string();
    }
    let att_list: Vec<String> = m
        .attachments
        .iter()
        .map(|a| {
            let disk_path = attachments_dir.join(&a.filename);
            format!("{} ({})", a.original_name, disk_path.display())
        })
        .collect();
    let att_block = format!("[Attached files: {}]", att_list.join(", "));
    if body.is_empty() {
        att_block
    } else {
        format!("{body}\n\n{att_block}")
    }
}

pub fn build_chat_history_turns(
    messages: &[ChatMessage],
    attachments_dir: &Path,
) -> Vec<integrations::AcpHistoryTurn> {
    let window: Vec<&ChatMessage> = messages
        .iter()
        .rev()
        .take(MAX_HISTORY_TURNS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|m| !m.content.trim().is_empty() || !m.attachments.is_empty())
        .collect();

    let last_idx = window.len().saturating_sub(1);
    window
        .into_iter()
        .enumerate()
        .map(|(idx, m)| {
            let raw = format_message_with_attachments(m, attachments_dir);
            let text = if idx < last_idx {
                truncate_middle_chars(&raw, MAX_HISTORY_MESSAGE_CHARS)
            } else {
                raw
            };
            let is_self_assistant = m.role != "user";
            let formatted = if is_self_assistant {
                format!("Assistant: {}", text.trim())
            } else {
                text.trim().to_string()
            };
            integrations::AcpHistoryTurn {
                id: m.id.clone(),
                formatted,
                is_self_assistant,
            }
        })
        .collect()
}

fn format_prompt_from_turns(turns: &[integrations::AcpHistoryTurn]) -> String {
    if turns.len() == 1 {
        return turns[0].formatted.clone();
    }
    turns
        .iter()
        .map(|t| {
            if t.is_self_assistant {
                t.formatted.clone()
            } else {
                format!("User: {}", t.formatted)
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn build_system_prompt(project: Option<&Project>) -> String {
    build_system_prompt_with_workspace(project, None, None)
}

pub fn build_system_prompt_with_workspace(
    project: Option<&Project>,
    workspace_override: Option<&Path>,
    branch: Option<&str>,
) -> String {
    let mut parts = vec![
        "You are a helpful, concise AI assistant in Clankers.".to_string(),
        "Respond clearly using markdown when helpful.".to_string(),
    ];
    if let Some(proj) = project {
        let effective_path = workspace_override
            .filter(|w| w.is_dir())
            .map(|w| w.to_string_lossy().to_string())
            .unwrap_or_else(|| proj.path.trim().to_string());
        if !effective_path.is_empty() && Path::new(&effective_path).is_dir() {
            if let Some(b) = branch.map(str::trim).filter(|s| !s.is_empty()) {
                parts.push(format!(
                    "Working repository: {} ({}) [branch: {}]",
                    proj.name, effective_path, b
                ));
            } else {
                parts.push(format!("Working repository: {} ({})", proj.name, effective_path));
            }
            if !proj.description.trim().is_empty() {
                parts.push(format!("Repository description: {}", proj.description.trim()));
            }
        }
    }
    parts.join("\n")
}

pub fn stream_chat_reply(
    chat_id: String,
    model: Option<String>,
    project: Option<Project>,
    history: Vec<ChatMessage>,
    settings: AppSettings,
    attachments_dir: PathBuf,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let (provider, resolved_model) = resolve_provider_and_model(model.as_deref(), &settings);
        let sys = build_system_prompt(project.as_ref());
        let turns = build_chat_history_turns(&history, &attachments_dir);
        let prompt = format_prompt_from_turns(&turns);

        let model_opt = (!resolved_model.trim().is_empty()).then_some(resolved_model.as_str());
        let working_dir: Option<String> = project
            .as_ref()
            .map(|p| p.path.trim())
            .filter(|s| !s.is_empty() && Path::new(s).is_dir())
            .map(str::to_string);
        let extra_dirs: Vec<String> = Vec::new();
        let scope = format!("chat:{chat_id}");

        if provider == "claude_code" {
            let session_req = integrations::ClaudeSessionRequest {
                scope,
                history_turns: turns,
                delta_suffix: None,
            };
            let result = integrations::stream_claude_code_with_session(
                &sys,
                &prompt,
                model_opt,
                working_dir.as_deref(),
                &extra_dirs,
                &settings,
                Some(&session_req),
                &tx,
            )
            .await;
            if let Err(err) = result {
                let _ = tx.send(Err(err)).await;
            }
            return;
        }

        let key = integrations::build_acp_session_key(
            scope,
            model_opt,
            &sys,
            working_dir.as_deref(),
            &settings,
        );
        let session_req = integrations::AcpSessionRequest {
            key,
            history_turns: turns,
            delta_suffix: None,
        };
        let result = integrations::stream_antigravity_acp_with_session(
            &sys,
            &prompt,
            model_opt,
            working_dir.as_deref(),
            &extra_dirs,
            &settings,
            Some(&session_req),
            &tx,
        )
        .await;
        if let Err(err) = result {
            let _ = tx.send(Err(err)).await;
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Attachment;

    #[test]
    fn test_resolve_provider_and_model() {
        let settings = AppSettings::default();
        assert_eq!(
            resolve_provider_and_model(None, &settings),
            ("antigravity", "neon".to_string())
        );
        assert_eq!(
            resolve_provider_and_model(Some("hydrogen"), &settings),
            ("antigravity", "hydrogen".to_string())
        );
        assert_eq!(
            resolve_provider_and_model(Some("claude-sonnet-4-6"), &settings),
            ("claude_code", "claude-sonnet-4-6".to_string())
        );
        assert_eq!(
            resolve_provider_and_model(Some("opus"), &settings),
            ("claude_code", "opus".to_string())
        );
    }

    #[test]
    fn test_truncate_middle_chars_utf8_safe() {
        assert_eq!(truncate_middle_chars("hello", 10), "hello");
        let s = "🦀".repeat(50) + &"中".repeat(50);
        let out = truncate_middle_chars(&s, 20);
        assert!(out.starts_with(&"🦀".repeat(12)));
        assert!(out.ends_with(&"中".repeat(8)));
        assert!(out.contains("80 chars omitted"));
    }

    #[test]
    fn test_build_chat_history_turns_includes_attachments() {
        let msgs = vec![ChatMessage {
            id: "m1".into(),
            chat_id: "c1".into(),
            role: "user".into(),
            content: "Check this screenshot".into(),
            model: None,
            attachments: vec![Attachment {
                id: "att-1".into(),
                filename: "att-1.png".into(),
                original_name: "screen.png".into(),
                mime: "image/png".into(),
                size: 123,
                url: "/api/attachments/att-1.png".into(),
                is_image: true,
                created_at: String::new(),
            }],
            thoughts: vec![],
            tool_calls: vec![],
            plan: vec![],
            context_items: vec![],
            created_at: String::new(),
        }];
        let turns = build_chat_history_turns(&msgs, Path::new("/tmp/att"));
        assert_eq!(turns.len(), 1);
        assert!(turns[0].formatted.contains("Check this screenshot"));
        assert!(turns[0].formatted.contains("screen.png (/tmp/att/att-1.png)"));
    }
}
