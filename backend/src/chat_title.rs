use crate::integrations;
use crate::models::{
    AppSettings, Chat, ChatMessage, RoutingSuggestion, TopicDivergenceSuggestion,
    WorkOverlapSuggestion,
};
use crate::routes::AppState;
use crate::work::{
    self, extract_linear_keys, find_deterministic_overlaps, list_work_items,
    overlap_match_to_suggestion, upsert_work_item, UpsertWorkItemReq, WorkItem,
    WorkOverlapCheckReq,
};
use crate::ws::ServerEvent;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::env;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::mpsc;

const TITLE_EVAL_TIMEOUT_SECS: u64 = 20;
const MAX_PROMPT_MESSAGES: usize = 8;
const MAX_MSG_SNIPPET_CHARS: usize = 500;
const MAX_TITLE_CHARS: usize = 52;
const MAX_REASON_CHARS: usize = 110;

/// Coordinates background chat-title and topic-divergence evaluations per chat.
/// Guarantees at most one in-flight LLM call per chat, coalescing rapid updates
/// into a single follow-up pass with latest-wins semantics.
#[derive(Clone, Default)]
pub struct ChatTitleCoordinator {
    inner: Arc<Mutex<CoordinatorState>>,
}

#[derive(Default)]
struct CoordinatorState {
    generations: HashMap<String, u64>,
    in_flight: HashSet<String>,
    pending_rerun: HashSet<String>,
}

impl ChatTitleCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Schedule a non-blocking background evaluation for `chat_id`.
    pub fn schedule(&self, state: AppState, chat_id: String) {
        // Always perform lightweight deterministic Work Board sync + overlap check immediately,
        // even when LLM auto-titling is disabled or in tests.
        sync_chat_work_and_deterministic_overlap(&state, &chat_id);

        if cfg!(test) || env_flag_enabled("CLANKERS_DISABLE_AUTO_TITLE") {
            return;
        }

        let should_spawn = {
            let mut guard = match self.inner.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            let gen = guard.generations.entry(chat_id.clone()).or_insert(0);
            *gen += 1;
            if guard.in_flight.contains(&chat_id) {
                guard.pending_rerun.insert(chat_id.clone());
                false
            } else {
                guard.in_flight.insert(chat_id.clone());
                true
            }
        };

        if !should_spawn {
            return;
        }

        let coordinator = self.clone();
        tokio::spawn(async move {
            loop {
                let start_gen = {
                    let guard = match coordinator.inner.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    *guard.generations.get(&chat_id).unwrap_or(&0)
                };

                evaluate_and_apply_chat(&state, &chat_id, &coordinator, start_gen).await;

                let run_again = {
                    let mut guard = match coordinator.inner.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    if guard.pending_rerun.remove(&chat_id) {
                        true
                    } else {
                        guard.in_flight.remove(&chat_id);
                        false
                    }
                };
                if !run_again {
                    break;
                }
            }
        });
    }

    fn is_generation_current(&self, chat_id: &str, expected_gen: u64) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.generations.get(chat_id).copied())
            .is_some_and(|cur| cur == expected_gen)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEvaluationResult {
    pub title: Option<String>,
    pub divergence: Option<TopicDivergenceSuggestion>,
    pub work_summary: Option<String>,
    pub overlap_work_id: Option<String>,
    pub overlap_reason: Option<String>,
    pub routing_suggestion: Option<RoutingSuggestion>,
}

#[derive(Debug, Deserialize)]
struct RawRoutingSuggestion {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    target_agent_id: Option<String>,
    #[serde(default)]
    target_model: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawEvalPayload {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    diverged: bool,
    #[serde(default)]
    suggested_title: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    work_summary: Option<String>,
    #[serde(default)]
    overlap_work_id: Option<String>,
    #[serde(default)]
    overlap_reason: Option<String>,
    #[serde(default)]
    routing_suggestion: Option<RawRoutingSuggestion>,
}

/// Deterministically registers/updates the chat's Work Item and checks for exact
/// Linear-key / branch / keyword overlaps against other active Work Items.
pub fn sync_chat_work_and_deterministic_overlap(state: &AppState, chat_id: &str) {
    let chat = match state.db.get_chat(chat_id) {
        Ok(Some(c)) => c,
        _ => return,
    };
    if chat.parent_chat_id.is_some() || chat.archived {
        return;
    }
    let messages = match state.db.list_messages(chat_id) {
        Ok(m) if !m.is_empty() => m,
        _ => return,
    };

    let mut combined_user_text = String::new();
    for msg in messages.iter().filter(|m| m.role == "user").take(4) {
        if !combined_user_text.is_empty() {
            combined_user_text.push(' ');
        }
        combined_user_text.push_str(&msg.content);
        for ctx in &msg.context_items {
            combined_user_text.push(' ');
            combined_user_text.push_str(&ctx.title);
            combined_user_text.push(' ');
            combined_user_text.push_str(&ctx.subtitle);
        }
    }

    let mut linear_keys = extract_linear_keys(&chat.title);
    if let Some(ref b) = chat.branch {
        linear_keys.extend(extract_linear_keys(b));
    }
    linear_keys.extend(extract_linear_keys(&combined_user_text));
    let linear_keys = work::normalize_linear_keys(&linear_keys);

    let first_user_preview = messages
        .iter()
        .find(|m| m.role == "user")
        .map(|m| truncate_chars(&m.content.split_whitespace().collect::<Vec<_>>().join(" "), 180))
        .unwrap_or_default();

    let existing_work = work::get_work_item_by_chat(&state.db, chat_id).ok().flatten();
    let summary = existing_work
        .as_ref()
        .map(|w| w.summary.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or(first_user_preview);

    // Check overlaps before upserting this chat's own work item
    if let Ok(overlaps) = find_deterministic_overlaps(
        &state.db,
        &WorkOverlapCheckReq {
            title: Some(chat.title.clone()),
            summary: Some(summary.clone()),
            text: Some(combined_user_text),
            project_id: chat.project_id.clone(),
            branch: chat.branch.clone(),
            linear_keys: linear_keys.clone(),
            areas: Vec::new(),
            exclude_chat_id: Some(chat.id.clone()),
            exclude_work_id: existing_work.as_ref().map(|w| w.id.clone()),
        },
    ) {
        if let Some(best) = overlaps.first() {
            let suggestion = overlap_match_to_suggestion(best);
            if let Ok(Some(updated_chat)) =
                state.db.set_chat_work_overlap(chat_id, Some(suggestion))
            {
                state.events.publish(ServerEvent::ChatUpdated(updated_chat));
            }
        }
    }

    let owner = chat
        .created_by
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "user".to_string());

    if let Ok(item) = upsert_work_item(
        &state.db,
        UpsertWorkItemReq {
            id: existing_work.map(|w| w.id),
            title: chat.title.clone(),
            summary: Some(summary),
            status: None, // preserve existing status or default to in_flight
            project_id: chat.project_id.clone(),
            branch: chat.branch.clone(),
            chat_id: Some(chat.id.clone()),
            swarm_id: None,
            linear_keys: if linear_keys.is_empty() {
                None
            } else {
                Some(linear_keys)
            },
            areas: None,
            owner: Some(owner),
        },
    ) {
        state.events.publish(ServerEvent::WorkUpdated {
            work_item_id: Some(item.id),
        });
    }
}

async fn evaluate_and_apply_chat(
    state: &AppState,
    chat_id: &str,
    coordinator: &ChatTitleCoordinator,
    start_gen: u64,
) {
    let chat = match state.db.get_chat(chat_id) {
        Ok(Some(c)) => c,
        _ => return,
    };

    // Skip side chats and archived chats.
    if chat.parent_chat_id.is_some() || chat.archived {
        return;
    }

    let messages = match state.db.list_messages(chat_id) {
        Ok(m) if !m.is_empty() => m,
        _ => return,
    };

    let project_name = chat
        .project_id
        .as_deref()
        .and_then(|pid| state.db.get_project(pid).ok().flatten())
        .map(|p| p.name);

    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_eval_workspace(state, &chat, &settings);

    let other_active_work: Vec<WorkItem> = list_work_items(&state.db, None, None, false, None)
        .unwrap_or_default()
        .into_iter()
        .filter(|w| w.chat_id.as_deref() != Some(chat_id))
        .filter(|w| {
            // Prioritize same-project work or any work with Linear keys
            w.project_id == chat.project_id || !w.linear_keys.is_empty()
        })
        .take(12)
        .collect();

    let has_linked_swarm = !state.swarms.list_for_chat(Some(chat_id)).is_empty();

    let (system_prompt, user_prompt) = build_evaluation_prompts_full(
        &chat,
        project_name.as_deref(),
        &messages,
        &other_active_work,
        has_linked_swarm,
    );

    let Some(raw_output) =
        run_lightweight_eval(&chat.agent_id, &workspace, &system_prompt, &user_prompt, &settings)
            .await
    else {
        return;
    };

    // Drop stale results if another turn started while this evaluation was running.
    if !coordinator.is_generation_current(chat_id, start_gen) {
        return;
    }

    let Some(eval) = parse_evaluation_output(&raw_output, &messages) else {
        return;
    };

    let auto_title = if chat.title_locked {
        None
    } else {
        eval.title.as_deref()
    };

    if auto_title.is_some() || eval.divergence.is_some() {
        if let Ok(Some(updated)) =
            state
                .db
                .apply_chat_evaluation(chat_id, auto_title, eval.divergence)
        {
            state.events.publish(ServerEvent::ChatUpdated(updated));
        }
    }

    // Update this chat's Work Item with the refined title & 1-line summary.
    let refined_title = auto_title
        .map(str::to_string)
        .unwrap_or_else(|| chat.title.clone());
    if eval.work_summary.is_some() || auto_title.is_some() {
        if let Ok(item) = upsert_work_item(
            &state.db,
            UpsertWorkItemReq {
                title: refined_title,
                summary: eval.work_summary.clone(),
                project_id: chat.project_id.clone(),
                branch: chat.branch.clone(),
                chat_id: Some(chat.id.clone()),
                ..Default::default()
            },
        ) {
            state.events.publish(ServerEvent::WorkUpdated {
                work_item_id: Some(item.id),
            });
        }
    }

    // Apply semantic overlap suggestion if the LLM flagged an existing active Work Item.
    if let Some(ref overlap_id) = eval.overlap_work_id {
        if let Some(matched) = other_active_work.iter().find(|w| &w.id == overlap_id) {
            let suggestion = WorkOverlapSuggestion {
                work_item_id: matched.id.clone(),
                work_title: matched.title.clone(),
                existing_chat_id: matched.chat_id.clone(),
                existing_swarm_id: matched.swarm_id.clone(),
                linear_keys: matched.linear_keys.clone(),
                reason: eval
                    .overlap_reason
                    .clone()
                    .unwrap_or_else(|| format!("Overlaps with in-flight work: {}", matched.title)),
                kind: "topic".to_string(),
                detected_at: Utc::now().to_rfc3339(),
            };
            if let Ok(Some(updated_chat)) =
                state.db.set_chat_work_overlap(chat_id, Some(suggestion))
            {
                state.events.publish(ServerEvent::ChatUpdated(updated_chat));
            }
        }
    }

    // Apply execution/model routing suggestion if applicable and not redundant with current chat setup.
    if let Some(routing) = filter_routing_suggestion_for_chat(
        eval.routing_suggestion,
        &chat,
        &messages,
        has_linked_swarm,
    ) {
        if let Ok(Some(updated_chat)) =
            state.db.set_chat_routing_suggestion(chat_id, Some(routing))
        {
            state.events.publish(ServerEvent::ChatUpdated(updated_chat));
        }
    }
}

fn resolve_eval_workspace(state: &AppState, chat: &Chat, settings: &AppSettings) -> std::path::PathBuf {
    if let Some(wt) = chat
        .worktree_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let p = Path::new(wt);
        if p.is_dir() {
            return p.to_path_buf();
        }
    }
    if let Some(pid) = chat.project_id.as_deref() {
        if let Ok(Some(proj)) = state.db.get_project(pid) {
            let p = proj.path.trim();
            if !p.is_empty() && Path::new(p).is_dir() {
                return std::path::PathBuf::from(p);
            }
        }
    }
    let cfg_dir = settings.antigravity_working_dir.trim();
    if !cfg_dir.is_empty() && Path::new(cfg_dir).is_dir() {
        return std::path::PathBuf::from(cfg_dir);
    }
    env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
}

pub fn build_evaluation_prompts(
    chat: &Chat,
    project_name: Option<&str>,
    messages: &[ChatMessage],
) -> (String, String) {
    build_evaluation_prompts_with_work(chat, project_name, messages, &[])
}

pub fn build_evaluation_prompts_with_work(
    chat: &Chat,
    project_name: Option<&str>,
    messages: &[ChatMessage],
    other_active_work: &[WorkItem],
) -> (String, String) {
    build_evaluation_prompts_full(chat, project_name, messages, other_active_work, false)
}

pub fn build_evaluation_prompts_full(
    chat: &Chat,
    project_name: Option<&str>,
    messages: &[ChatMessage],
    other_active_work: &[WorkItem],
    has_linked_swarm: bool,
) -> (String, String) {
    let system_prompt = r#"You are a fast background summarizer and execution-fit classifier for an AI coding workspace.
Given a chat's current title, current mode/model, recent conversation messages (plus any attached context items or files), and optionally a list of OTHER work items currently in flight, reply ONLY with a single valid JSON object (no markdown fences, no commentary):
{
  "title": "Short 3-6 word action phrase",
  "diverged": false,
  "suggested_title": null,
  "reason": null,
  "work_summary": "One concise sentence (max 140 chars) describing what is being built or fixed",
  "overlap_work_id": null,
  "overlap_reason": null,
  "routing_suggestion": null
}

Rules for "title":
- Summarize what the user is CURRENTLY working on in 3-6 words (max 48 characters).
- Use a crisp gerund or action phrase in sentence case, e.g. "Improving footer UX", "Adding cancellation to dashboard", "Fixing WebSocket reconnect".
- No surrounding quotes, no trailing punctuation, no filler prefixes like "Chat about" or "Help with".
- If the latest message is only a short confirmation ("yes", "looks good", "go ahead", "thanks") or minor clarification on the same task, keep the current title unchanged.

Rules for "diverged" (topic divergence detection):
- Set "diverged": true ONLY when the chat already had an established task (at least 2 user turns) AND the latest user message clearly pivots to a separate, unrelated task or feature that would be better in a fresh chat (avoiding mega-chats).
- Normal follow-ups, bug fixes, tests, UI tweaks, or next steps on the same feature are NOT divergence ("diverged": false).
- When "diverged": true:
  - Set "suggested_title" to a short 3-6 word title for the new task.
  - Set "reason" to one concise sentence (max 90 chars) explaining the shift, e.g. "Shifted from footer UX to dashboard cancellation."
  - Still set "title" to the latest current focus.
- When "diverged": false, set "suggested_title": null and "reason": null.

Rules for "overlap_work_id" (duplicate/overlapping work detection):
- Only compare against items listed under "Other work currently in flight".
- Set "overlap_work_id" to the exact ID (e.g. "wrk_...") ONLY if this chat is clearly duplicating or substantially overlapping an existing in-flight item (same Linear ticket, same bug/feature, or same subsystem refactor).
- Otherwise set "overlap_work_id": null and "overlap_reason": null.
- When set, provide a crisp 1-sentence "overlap_reason" (max 100 chars).

Rules for "routing_suggestion" (opt-in mode/model recommendation — NEVER auto-runs):
- Default to null. Emit an object ONLY once the chat's goal and desired outcome are clearly defined AND the current chat mode/model is genuinely a poor or suboptimal fit for the task.
- Do NOT emit for quick Q&A, early open-ended brainstorming, tiny 1-file tweaks, or when the current mode/model already fits well.
- Shape when set:
  {
    "kind": "clank" | "orchestration" | "model",
    "label": "Short button/display name (e.g. Clank it, Orchestration, Claude Opus, Gemini 4 Helium)",
    "target_agent_id": "orchestration" | "claude" | "agy" | null,
    "target_model": "claude-opus-5-5-high" | "gemini-4-neon-high" | "gemini-4-helium-xhigh" | null,
    "reason": "One crisp sentence (max 100 chars) explaining why this fits better"
  }
- "clank": ONLY when the defined work spans multiple independent layers/tracks (e.g. UI + backend, multi-subsystem refactor, or large feature benefiting from parallel multi-provider lanes + cross-family review) AND "Linked Clank active" is false. Use label "Clank it", target_agent_id null, target_model null.
- "orchestration": When the defined work is multi-file implementation/scouting that benefits from a lead orchestrator delegating to sub-agents (without needing a full multi-provider Clank), AND current mode is NOT already "orchestration". Use label "Orchestration", target_agent_id "orchestration", target_model null.
- "model": When a specific single model is clearly a better fit than the current one:
  - Visual UI, design, layout, CSS, or styling currently on Gemini (agy) -> target_agent_id "claude", target_model "claude-opus-5-5-high", label "Claude Opus".
  - Deep architecture or hard multi-file debugging currently on a lightweight model (helium/haiku) -> target_agent_id "claude", target_model "claude-opus-5-5-high", label "Claude Opus" (or agy / gemini-4-neon-high / "Gemini 4 Neon").
  - Mechanical edits, tests, scripts, or repo scouting currently on a heavy model -> target_agent_id "agy", target_model "gemini-4-helium-xhigh", label "Gemini 4 Helium".
- NEVER suggest a mode or model family the chat is already using."#
        .to_string();

    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("Current sidebar title: {}", chat.title.trim()));
    lines.push(format!(
        "Current chat mode/model: {} / {}",
        chat.agent_id.trim(),
        chat.model.trim()
    ));
    lines.push(format!("Linked Clank active: {has_linked_swarm}"));
    if chat.title_locked {
        lines.push("Note: title was manually renamed by the user (keep evaluating divergence).".to_string());
    }
    if let Some(proj) = project_name.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Repository: {proj}"));
    }

    if !other_active_work.is_empty() {
        lines.push(String::new());
        lines.push("Other work currently in flight:".to_string());
        for w in other_active_work {
            let keys = if w.linear_keys.is_empty() {
                String::new()
            } else {
                format!(" [{}]", w.linear_keys.join(", "))
            };
            let summary = if w.summary.trim().is_empty() {
                String::new()
            } else {
                format!(" — {}", truncate_chars(w.summary.trim(), 120))
            };
            lines.push(format!("- {} ({}): {}{}{}", w.id, w.status, w.title, keys, summary));
        }
    }

    let user_turn_count = messages.iter().filter(|m| m.role == "user").count();
    lines.push(format!("Total user turns so far: {user_turn_count}"));
    lines.push(String::new());
    lines.push("Conversation (most recent turns):".to_string());

    let start = messages.len().saturating_sub(MAX_PROMPT_MESSAGES);
    if start > 0 {
        if let Some(first_user) = messages.iter().find(|m| m.role == "user") {
            lines.push(format!(
                "[Initial user topic]: {}",
                format_message_snippet(first_user, 220)
            ));
        }
    }

    for msg in &messages[start..] {
        let role = if msg.role == "user" {
            "User"
        } else {
            "Assistant"
        };
        let snippet = format_message_snippet(msg, MAX_MSG_SNIPPET_CHARS);
        if !snippet.is_empty() {
            lines.push(format!("{role}: {snippet}"));
        }
    }

    (system_prompt, lines.join("\n"))
}

fn format_message_snippet(msg: &ChatMessage, max_chars: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    let body = msg.content.trim();
    if !body.is_empty() {
        let collapsed: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
        parts.push(truncate_chars(&collapsed, max_chars));
    }
    if !msg.context_items.is_empty() {
        let ctx_list: Vec<String> = msg
            .context_items
            .iter()
            .take(4)
            .map(|c| {
                if c.subtitle.trim().is_empty() {
                    format!("[{}: {}]", c.kind, truncate_chars(c.title.trim(), 60))
                } else {
                    format!(
                        "[{}: {} — {}]",
                        c.kind,
                        truncate_chars(c.title.trim(), 50),
                        truncate_chars(c.subtitle.trim(), 40)
                    )
                }
            })
            .collect();
        parts.push(format!("Context: {}", ctx_list.join(", ")));
    }
    if !msg.attachments.is_empty() {
        let att_list: Vec<String> = msg
            .attachments
            .iter()
            .take(4)
            .map(|a| a.original_name.clone())
            .collect();
        parts.push(format!("Files: {}", att_list.join(", ")));
    }
    parts.join(" | ")
}

pub fn parse_evaluation_output(
    raw: &str,
    messages: &[ChatMessage],
) -> Option<ChatEvaluationResult> {
    let json_str = extract_json_object(raw)?;
    let parsed: RawEvalPayload = serde_json::from_str(json_str).ok()?;

    let title = parsed.title.as_deref().and_then(sanitize_title);

    let user_messages: Vec<&ChatMessage> = messages.iter().filter(|m| m.role == "user").collect();
    let divergence = if parsed.diverged && user_messages.len() >= 2 {
        let latest_user_id = user_messages.last()?.id.clone();
        let suggested = parsed
            .suggested_title
            .as_deref()
            .and_then(sanitize_title)
            .or_else(|| title.clone())?;
        let reason = parsed
            .reason
            .as_deref()
            .and_then(sanitize_reason)
            .unwrap_or_else(|| format!("Conversation shifted to {suggested}."));
        Some(TopicDivergenceSuggestion {
            suggested_title: suggested,
            reason,
            message_id: latest_user_id,
            detected_at: Utc::now().to_rfc3339(),
        })
    } else {
        None
    };

    let work_summary = parsed
        .work_summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, 180));
    let overlap_work_id = parsed
        .overlap_work_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let overlap_reason = parsed
        .overlap_reason
        .as_deref()
        .and_then(sanitize_reason);

    let latest_user_id = user_messages
        .last()
        .map(|m| m.id.clone())
        .unwrap_or_default();
    let routing_suggestion = parsed
        .routing_suggestion
        .and_then(|raw_rs| parse_routing_suggestion(raw_rs, &latest_user_id));

    if title.is_none()
        && divergence.is_none()
        && work_summary.is_none()
        && overlap_work_id.is_none()
        && routing_suggestion.is_none()
    {
        return None;
    }

    Some(ChatEvaluationResult {
        title,
        divergence,
        work_summary,
        overlap_work_id,
        overlap_reason,
        routing_suggestion,
    })
}

fn parse_routing_suggestion(
    raw: RawRoutingSuggestion,
    latest_user_id: &str,
) -> Option<RoutingSuggestion> {
    if latest_user_id.is_empty() {
        return None;
    }
    let kind = raw.kind.as_deref()?.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "clank" | "orchestration" | "model") {
        return None;
    }

    let reason = raw.reason.as_deref().and_then(sanitize_reason)?;

    let (target_agent_id, target_model, default_label) = match kind.as_str() {
        "clank" => (None, None, "Clank it".to_string()),
        "orchestration" => (
            Some("orchestration".to_string()),
            None,
            "Orchestration".to_string(),
        ),
        "model" => {
            let agent = raw
                .target_agent_id
                .as_deref()
                .map(str::trim)
                .filter(|s| matches!(s.to_ascii_lowercase().as_str(), "agy" | "claude" | "cursor"))
                .map(|s| s.to_ascii_lowercase());
            let model = raw
                .target_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
                .map(str::to_string)?;
            let inferred_agent = agent.unwrap_or_else(|| {
                let lower = model.to_ascii_lowercase();
                if lower.contains("claude")
                    || lower.contains("opus")
                    || lower.contains("sonnet")
                    || lower.contains("haiku")
                    || lower.contains("fable")
                {
                    "claude".to_string()
                } else {
                    "agy".to_string()
                }
            });
            let fallback_label = model.clone();
            (Some(inferred_agent), Some(model), fallback_label)
        }
        _ => return None,
    };

    let label = raw
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
        .map(|s| truncate_chars(s, 36))
        .unwrap_or(default_label);

    Some(RoutingSuggestion {
        kind,
        label,
        target_agent_id,
        target_model,
        reason,
        message_id: latest_user_id.to_string(),
        detected_at: Utc::now().to_rfc3339(),
    })
}

fn model_family_key(model: &str) -> Option<&'static str> {
    let lower = model.trim().to_ascii_lowercase();
    if lower.contains("opus") {
        Some("opus")
    } else if lower.contains("sonnet") {
        Some("sonnet")
    } else if lower.contains("haiku") {
        Some("haiku")
    } else if lower.contains("fable") {
        Some("fable")
    } else if lower.contains("neon") {
        Some("neon")
    } else if lower.contains("carbon") {
        Some("carbon")
    } else if lower.contains("helium") {
        Some("helium")
    } else if lower.contains("hydrogen") {
        Some("hydrogen")
    } else {
        None
    }
}

pub(crate) fn filter_routing_suggestion_for_chat(
    suggestion: Option<RoutingSuggestion>,
    chat: &Chat,
    messages: &[ChatMessage],
    has_linked_swarm: bool,
) -> Option<RoutingSuggestion> {
    let rs = suggestion?;
    match rs.kind.as_str() {
        "clank" => {
            if has_linked_swarm {
                return None;
            }
            let already_clanked = messages
                .iter()
                .any(|m| m.role == "user" && crate::skills::invokes_clank_skill(&m.content));
            if already_clanked {
                return None;
            }
            Some(rs)
        }
        "orchestration" => {
            if chat.agent_id.eq_ignore_ascii_case("orchestration") {
                return None;
            }
            Some(rs)
        }
        "model" => {
            let target_agent = rs.target_agent_id.as_deref().unwrap_or("");
            let target_model = rs.target_model.as_deref().unwrap_or("");
            if chat.agent_id.eq_ignore_ascii_case(target_agent) {
                if chat.model.eq_ignore_ascii_case(target_model) {
                    return None;
                }
                if let (Some(cur_fam), Some(tgt_fam)) =
                    (model_family_key(&chat.model), model_family_key(target_model))
                {
                    if cur_fam == tgt_fam {
                        return None;
                    }
                }
            }
            Some(rs)
        }
        _ => None,
    }
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end < start {
        return None;
    }
    Some(&trimmed[start..=end])
}

pub fn sanitize_title(raw: &str) -> Option<String> {
    let mut s = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();

    // Strip common markdown/quote wrappers.
    s = s
        .trim_start_matches(|c: char| matches!(c, '#' | '*' | '-' | '•' | '>' | ' '))
        .trim()
        .to_string();
    for prefix in ["Title:", "title:", "Summary:", "summary:"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim().to_string();
        }
    }
    s = s
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '“' | '”' | '‘' | '’'))
        .trim()
        .to_string();
    s = s
        .trim_end_matches(|c: char| matches!(c, '.' | ':' | ';' | '!' | ' '))
        .trim()
        .to_string();

    let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let lower = collapsed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "new chat" | "untitled" | "untitled chat" | "chat" | "null" | "none" | "n/a"
    ) {
        return None;
    }

    Some(truncate_chars(&collapsed, MAX_TITLE_CHARS))
}

fn sanitize_reason(raw: &str) -> Option<String> {
    let collapsed: String = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`'))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() || collapsed.eq_ignore_ascii_case("null") {
        return None;
    }
    Some(truncate_chars(&collapsed, MAX_REASON_CHARS))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let mut out: String = chars[..max_chars.saturating_sub(1)].iter().collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

async fn run_lightweight_eval(
    chat_agent_id: &str,
    workspace: &Path,
    system_prompt: &str,
    user_prompt: &str,
    settings: &AppSettings,
) -> Option<String> {
    // 1. Direct fast API keys when configured in environment.
    if let Some(key) = env_non_empty("GEMINI_API_KEY") {
        if let Some(raw) = call_gemini_flash(&key, system_prompt, user_prompt).await {
            return Some(raw);
        }
    }
    if let Some(key) = env_non_empty("ANTHROPIC_API_KEY") {
        if let Some(raw) = call_anthropic_haiku(&key, system_prompt, user_prompt).await {
            return Some(raw);
        }
    }

    // 2. Local authenticated CLIs using fast/lightweight tiers (no tools, no session persistence).
    let prefer_claude = chat_agent_id.eq_ignore_ascii_case("claude")
        || chat_agent_id.to_ascii_lowercase().contains("claude");
    let claude_bin = integrations::resolve_claude_cli(settings);
    let has_agy = integrations::resolve_antigravity_cli(settings).is_some();

    if prefer_claude {
        if let Some(ref bin) = claude_bin {
            if let Ok(txt) =
                run_claude_haiku_oneshot(bin, workspace, system_prompt, user_prompt).await
            {
                return Some(txt);
            }
        }
        if has_agy {
            if let Ok(txt) =
                run_antigravity_flash_oneshot(workspace, system_prompt, user_prompt, settings).await
            {
                return Some(txt);
            }
        }
    } else {
        if has_agy {
            if let Ok(txt) =
                run_antigravity_flash_oneshot(workspace, system_prompt, user_prompt, settings).await
            {
                return Some(txt);
            }
        }
        if let Some(ref bin) = claude_bin {
            if let Ok(txt) =
                run_claude_haiku_oneshot(bin, workspace, system_prompt, user_prompt).await
            {
                return Some(txt);
            }
        }
    }

    None
}

async fn call_gemini_flash(api_key: &str, system_prompt: &str, prompt: &str) -> Option<String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(TITLE_EVAL_TIMEOUT_SECS))
        .build()
        .ok()?;
    let model = env_non_empty("CLANKERS_TITLE_GEMINI_MODEL")
        .unwrap_or_else(|| "gemini-2.5-flash".to_string());
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    );
    let body = json!({
        "systemInstruction": { "parts": [{ "text": system_prompt }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
        "generationConfig": {
            "temperature": 0.2,
            "maxOutputTokens": 200,
            "responseMimeType": "application/json"
        }
    });
    let resp = http
        .post(&url)
        .header("x-goog-api-key", api_key)
        .json(&body)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: serde_json::Value = resp.json().await.ok()?;
    val.pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

async fn call_anthropic_haiku(api_key: &str, system_prompt: &str, prompt: &str) -> Option<String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(TITLE_EVAL_TIMEOUT_SECS))
        .build()
        .ok()?;
    let model = env_non_empty("CLANKERS_TITLE_ANTHROPIC_MODEL")
        .unwrap_or_else(|| "claude-haiku-4-5".to_string());
    let body = json!({
        "model": model,
        "max_tokens": 200,
        "temperature": 0.2,
        "system": system_prompt,
        "messages": [{ "role": "user", "content": prompt }]
    });
    let resp = http
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: serde_json::Value = resp.json().await.ok()?;
    val.pointer("/content/0/text")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

async fn run_claude_haiku_oneshot(
    bin: &Path,
    workspace: &Path,
    system_prompt: &str,
    prompt: &str,
) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    // Use Claude subscription OAuth rather than API billing env vars.
    cmd.env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN");

    let args = vec![
        "-p".to_string(),
        "--output-format".to_string(),
        "text".to_string(),
        "--no-session-persistence".to_string(),
        "--tools".to_string(),
        "".to_string(),
        "--max-turns".to_string(),
        "1".to_string(),
        "--model".to_string(),
        "haiku".to_string(),
        "--system-prompt".to_string(),
        system_prompt.to_string(),
    ];

    cmd.args(&args)
        .current_dir(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn claude CLI: {e}"))?;

    let stdin_opt = child.stdin.take();
    let prompt_bytes = prompt.as_bytes().to_vec();

    let output = tokio::time::timeout(Duration::from_secs(TITLE_EVAL_TIMEOUT_SECS), async move {
        let write_fut = async {
            if let Some(mut stdin) = stdin_opt {
                let res = stdin.write_all(&prompt_bytes).await;
                let _ = stdin.shutdown().await;
                res.map_err(|e| format!("Failed to write prompt to claude stdin: {e}"))
            } else {
                Ok(())
            }
        };
        let wait_fut = async {
            child
                .wait_with_output()
                .await
                .map_err(|e| format!("Claude CLI wait failed: {e}"))
        };
        let (write_res, wait_res) = tokio::join!(write_fut, wait_fut);
        match wait_res {
            Ok(out) => {
                if let Err(e) = write_res {
                    if out.status.success() {
                        Ok(out)
                    } else {
                        Err(e)
                    }
                } else {
                    Ok(out)
                }
            }
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(|_| format!("Claude title eval timed out after {TITLE_EVAL_TIMEOUT_SECS}s"))??;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Claude CLI exited with {}", output.status)
        } else {
            stderr
        });
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        Err("Claude CLI returned empty response".to_string())
    } else {
        Ok(text)
    }
}

async fn run_antigravity_flash_oneshot(
    workspace: &Path,
    system_prompt: &str,
    prompt: &str,
    settings: &AppSettings,
) -> Result<String, String> {
    if integrations::resolve_antigravity_cli(settings).is_none() {
        return Err("Antigravity CLI not found".to_string());
    }
    let (tx, mut rx) = mpsc::channel::<Result<String, String>>(64);
    let working_dir = workspace.to_string_lossy().to_string();
    let sys = system_prompt.to_string();
    let user_prompt = prompt.to_string();
    let mut settings_clone = settings.clone();
    // Run isolated without tools or heavy customizations.
    settings_clone.execution_mode = "Off".to_string();
    settings_clone.antigravity_permission_mode = "default".to_string();
    settings_clone.antigravity_minimal_customizations = true;

    let mut driver = tokio::spawn(async move {
        integrations::stream_antigravity_acp_with_session(
            &sys,
            &user_prompt,
            Some("flash"),
            Some(&working_dir),
            &[],
            &settings_clone,
            None,
            &tx,
        )
        .await
    });

    let timed = tokio::time::timeout(Duration::from_secs(TITLE_EVAL_TIMEOUT_SECS), async {
        let mut out = String::new();
        while let Some(item) = rx.recv().await {
            match item {
                Ok(chunk) => out.push_str(&chunk),
                Err(e) => return Err(e),
            }
        }
        match (&mut driver).await {
            Ok(Ok(())) => Ok(out),
            Ok(Err(e)) => {
                if out.trim().is_empty() {
                    Err(e)
                } else {
                    Ok(out)
                }
            }
            Err(e) => Err(format!("Antigravity task join error: {e}")),
        }
    })
    .await;

    let collected = match timed {
        Ok(res) => res?,
        Err(_) => {
            driver.abort();
            return Err(format!(
                "Antigravity title eval timed out after {TITLE_EVAL_TIMEOUT_SECS}s"
            ));
        }
    };

    let trimmed = collected.trim().to_string();
    if trimmed.is_empty() {
        Err("Antigravity CLI returned empty response".to_string())
    } else {
        Ok(trimmed)
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_flag_enabled(name: &str) -> bool {
    env_non_empty(name)
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AttachedContextItem, Attachment};

    fn make_msg(id: &str, role: &str, content: &str) -> ChatMessage {
        ChatMessage {
            id: id.to_string(),
            chat_id: "chat-1".to_string(),
            role: role.to_string(),
            content: content.to_string(),
            model: None,
            attachments: vec![],
            thoughts: vec![],
            tool_calls: vec![],
            plan: vec![],
            context_items: vec![],
            created_at: Utc::now().to_rfc3339(),
        }
    }

    #[test]
    fn sanitize_title_cleans_quotes_punctuation_and_rejects_placeholders() {
        assert_eq!(
            sanitize_title("  \"Improving footer UX.\"  ").as_deref(),
            Some("Improving footer UX")
        );
        assert_eq!(
            sanitize_title("Title: Adding cancellation to dashboard!").as_deref(),
            Some("Adding cancellation to dashboard")
        );
        assert_eq!(sanitize_title("New Chat"), None);
        assert_eq!(sanitize_title("null"), None);
        assert_eq!(sanitize_title("   "), None);
    }

    #[test]
    fn parse_evaluation_extracts_fenced_json_and_blocks_single_turn_divergence() {
        let one_turn = vec![make_msg("m1", "user", "Let's improve the footer spacing")];
        let raw = "```json\n{\"title\": \"Improving footer UX\", \"diverged\": true, \"suggested_title\": \"Improving footer UX\", \"reason\": \"New topic\"}\n```";
        let res = parse_evaluation_output(raw, &one_turn).expect("should parse");
        assert_eq!(res.title.as_deref(), Some("Improving footer UX"));
        // Single-turn chats cannot diverge from themselves.
        assert!(res.divergence.is_none());
    }

    #[test]
    fn parse_evaluation_captures_multi_turn_divergence() {
        let msgs = vec![
            make_msg("m1", "user", "Let's polish the footer layout and links"),
            make_msg("m2", "assistant", "Updated footer layout and responsive columns."),
            make_msg("m3", "user", "Now add a cancellation flow to the billing dashboard"),
        ];
        let raw = r#"{"title":"Adding cancellation to dashboard","diverged":true,"suggested_title":"Adding cancellation to dashboard","reason":"Shifted from footer layout polish to billing cancellation."}"#;
        let res = parse_evaluation_output(raw, &msgs).expect("should parse");
        assert_eq!(res.title.as_deref(), Some("Adding cancellation to dashboard"));
        let div = res.divergence.expect("should detect divergence");
        assert_eq!(div.suggested_title, "Adding cancellation to dashboard");
        assert_eq!(div.message_id, "m3");
        assert!(div.reason.contains("billing cancellation"));
    }

    #[test]
    fn build_evaluation_prompts_includes_context_items_and_attachments() {
        let chat = Chat {
            id: "c1".into(),
            title: "Improving footer UX".into(),
            title_locked: false,
            topic_divergence: None,
            work_overlap: None,
            routing_suggestion: None,
            model: "neon".into(),
            agent_id: "agy".into(),
            project_id: None,
            branch: None,
            worktree_path: None,
            handoff_from_chat_id: None,
            parent_chat_id: None,
            quoted_text: None,
            pinned: false,
            archived: false,
            context_usage: None,
            created_by: None,
            inbox_state: None,
            inbox_badge: None,
            inbox_summary: None,
            inbox_draft_prompt: None,
            inbox_context_items: Vec::new(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        };
        let mut msg = make_msg("m1", "user", "Let's tackle this ticket");
        msg.context_items.push(AttachedContextItem {
            id: "ctx-1".into(),
            kind: "linear".into(),
            ref_id: "ENG-42".into(),
            title: "ENG-42 Add cancellation to dashboard".into(),
            subtitle: "In Progress".into(),
            url: None,
            snippet: String::new(),
            metadata: None,
        });
        msg.attachments.push(Attachment {
            id: "att-1".into(),
            filename: "att-1.png".into(),
            original_name: "dashboard-cancel.png".into(),
            mime: "image/png".into(),
            size: 123,
            url: "/api/attachments/att-1.png".into(),
            is_image: true,
            created_at: String::new(),
        });

        let (_sys, user) = build_evaluation_prompts(&chat, Some("clankers"), &[msg]);
        assert!(user.contains("Repository: clankers"));
        assert!(user.contains("ENG-42 Add cancellation to dashboard"));
        assert!(user.contains("dashboard-cancel.png"));
        assert!(user.contains("Current chat mode/model: agy / neon"));
    }

    #[test]
    fn parse_and_filter_routing_suggestions() {
        let msgs = vec![
            make_msg("m1", "user", "Let's redesign the settings modal and add a new backend API + DB schema"),
            make_msg("m2", "assistant", "Sounds good, here is the plan across UI and Rust backend."),
        ];
        let raw_clank = r#"{"title":"Redesigning settings modal","routing_suggestion":{"kind":"clank","label":"Clank it","reason":"Spans visual UI and Rust backend layers."}}"#;
        let parsed = parse_evaluation_output(raw_clank, &msgs).expect("should parse");
        let rs = parsed.routing_suggestion.expect("should have routing suggestion");
        assert_eq!(rs.kind, "clank");
        assert_eq!(rs.label, "Clank it");
        assert_eq!(rs.message_id, "m1");

        let mut chat = Chat {
            id: "c1".into(),
            title: "Redesigning settings modal".into(),
            title_locked: false,
            topic_divergence: None,
            work_overlap: None,
            routing_suggestion: None,
            model: "gemini-4-neon-high".into(),
            agent_id: "agy".into(),
            project_id: None,
            branch: None,
            worktree_path: None,
            handoff_from_chat_id: None,
            parent_chat_id: None,
            quoted_text: None,
            pinned: false,
            archived: false,
            context_usage: None,
            created_by: None,
            inbox_state: None,
            inbox_badge: None,
            inbox_summary: None,
            inbox_draft_prompt: None,
            inbox_context_items: Vec::new(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        };

        // Clank suggestion passes when no swarm linked, suppressed when swarm linked
        assert!(filter_routing_suggestion_for_chat(Some(rs.clone()), &chat, &msgs, false).is_some());
        assert!(filter_routing_suggestion_for_chat(Some(rs), &chat, &msgs, true).is_none());

        // Orchestration suggestion suppressed if already in orchestration mode
        let raw_orch = r#"{"routing_suggestion":{"kind":"orchestration","label":"Orchestration","target_agent_id":"orchestration","reason":"Multi-file work suits orchestrator + sub-agents."}}"#;
        let orch = parse_evaluation_output(raw_orch, &msgs)
            .expect("should parse")
            .routing_suggestion
            .expect("orch suggestion");
        assert!(filter_routing_suggestion_for_chat(Some(orch.clone()), &chat, &msgs, false).is_some());
        chat.agent_id = "orchestration".into();
        assert!(filter_routing_suggestion_for_chat(Some(orch), &chat, &msgs, false).is_none());

        // Model suggestion suppressed if already on same model family
        let raw_model = r#"{"routing_suggestion":{"kind":"model","label":"Claude Opus","target_agent_id":"claude","target_model":"claude-opus-5-5-high","reason":"Visual UI work fits Claude Opus best."}}"#;
        let model_rs = parse_evaluation_output(raw_model, &msgs)
            .expect("should parse")
            .routing_suggestion
            .expect("model suggestion");
        chat.agent_id = "agy".into();
        assert!(filter_routing_suggestion_for_chat(Some(model_rs.clone()), &chat, &msgs, false).is_some());
        chat.agent_id = "claude".into();
        chat.model = "claude-opus-5-5-medium".into();
        assert!(filter_routing_suggestion_for_chat(Some(model_rs), &chat, &msgs, false).is_none());
    }
}
