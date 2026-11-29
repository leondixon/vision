use crate::models::{Bot, Thread};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadPlan {
    pub title: String,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub participants: Vec<String>,
    #[serde(default)]
    pub kickoff: String,
}

pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_hyphen = false;
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_hyphen = false;
        } else if !prev_hyphen && !out.is_empty() {
            out.push('-');
            prev_hyphen = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "thread".to_string()
    } else if trimmed.len() > 48 {
        trimmed[..48].trim_end_matches('-').to_string()
    } else {
        trimmed.to_string()
    }
}

fn find_ascii_ci(haystack: &str, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

/// Extracts a fenced ```thread-plan ... ``` JSON block from a Chief of Staff response,
/// returning `(cleaned_prose, Option<ThreadPlan>)`.
/// UTF-8 safe: never slices `raw` using byte offsets from `raw.to_lowercase()`.
pub fn parse_thread_plan(raw: &str) -> (String, Option<ThreadPlan>) {
    let needle = b"```thread-plan";
    let fence_start = match find_ascii_ci(raw, needle) {
        Some(idx) => idx,
        None => return (raw.trim().to_string(), None),
    };

    let after_open = &raw[fence_start + needle.len()..];
    let newline_offset = match after_open.find('\n') {
        Some(n) => n + 1,
        None => return (raw.trim().to_string(), None),
    };
    let json_region = &after_open[newline_offset..];
    let close_offset = match json_region.find("```") {
        Some(c) => c,
        None => return (raw.trim().to_string(), None),
    };

    let json_str = json_region[..close_offset].trim();
    let block_end = fence_start + needle.len() + newline_offset + close_offset + 3;

    let plan = serde_json::from_str::<ThreadPlan>(json_str).ok();
    if plan.is_some() {
        let before = raw[..fence_start].trim_end();
        let after = raw[block_end..].trim_start();
        let cleaned = match (before.is_empty(), after.is_empty()) {
            (true, true) => String::new(),
            (false, true) => before.to_string(),
            (true, false) => after.to_string(),
            (false, false) => format!("{}\n\n{}", before, after),
        };
        (cleaned, plan)
    } else {
        (raw.trim().to_string(), None)
    }
}

/// Streaming filter that strips ```thread-plan ... ``` fenced blocks from live SSE deltas
/// so raw JSON never flashes in the UI.
pub struct ThreadPlanStreamFilter {
    pending: String,
    in_plan_block: bool,
    seen_open_newline: bool,
}

impl ThreadPlanStreamFilter {
    pub fn new() -> Self {
        Self {
            pending: String::new(),
            in_plan_block: false,
            seen_open_newline: false,
        }
    }

    pub fn push(&mut self, delta: &str) -> String {
        self.pending.push_str(delta);
        let mut emitted = String::new();
        let needle = b"```thread-plan";

        loop {
            if self.in_plan_block {
                if !self.seen_open_newline {
                    if let Some(nl) = self.pending.find('\n') {
                        self.pending.drain(..=nl);
                        self.seen_open_newline = true;
                    } else {
                        break;
                    }
                }
                if let Some(close) = self.pending.find("```") {
                    self.pending.drain(..close + 3);
                    self.in_plan_block = false;
                    self.seen_open_newline = false;
                    continue;
                } else {
                    // Keep only last 2 bytes in case "```" spans chunks
                    if self.pending.len() > 2 {
                        let mut cut = self.pending.len() - 2;
                        while cut > 0 && !self.pending.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        self.pending.drain(..cut);
                    }
                    break;
                }
            } else if let Some(idx) = find_ascii_ci(&self.pending, needle) {
                emitted.push_str(&self.pending[..idx]);
                self.pending.drain(..idx + needle.len());
                self.in_plan_block = true;
                self.seen_open_newline = false;
                continue;
            } else {
                // Hold back any trailing partial prefix of "```thread-plan"
                let hold = trailing_ascii_ci_prefix_len(&self.pending, needle);
                let emit_len = self.pending.len() - hold;
                if emit_len > 0 {
                    emitted.push_str(&self.pending[..emit_len]);
                    self.pending.drain(..emit_len);
                }
                break;
            }
        }

        emitted
    }

    pub fn finish(&mut self) -> String {
        if self.in_plan_block {
            self.pending.clear();
            String::new()
        } else {
            std::mem::take(&mut self.pending)
        }
    }
}

fn trailing_ascii_ci_prefix_len(s: &str, needle: &[u8]) -> usize {
    let bytes = s.as_bytes();
    let max_check = (needle.len() - 1).min(bytes.len());
    for len in (1..=max_check).rev() {
        let start = bytes.len() - len;
        if s.is_char_boundary(start) && bytes[start..].eq_ignore_ascii_case(&needle[..len]) {
            return len;
        }
    }
    0
}

pub fn build_chief_of_staff_context(bots: &[Bot], threads: &[Thread]) -> String {
    let mut lines = Vec::new();
    lines.push(
        "You are the user's Chief of Staff. Your job is to orientate incoming work, break down initiatives, \
         and spin up focused Slack-like multi-bot threads with the right specialists."
            .to_string(),
    );

    if !bots.is_empty() {
        lines.push("Available workspace bots:".to_string());
        for b in bots {
            let provider = b.provider.as_deref().unwrap_or("default");
            lines.push(format!(
                "- {} (id: `{}`, role: {}, provider: {}): {}",
                b.name,
                b.id,
                b.role,
                provider,
                if b.description.trim().is_empty() {
                    "General specialist"
                } else {
                    b.description.trim()
                }
            ));
        }
    }

    if !threads.is_empty() {
        lines.push("Active threads:".to_string());
        for t in threads.iter().filter(|t| t.status == "active").take(10) {
            let names: Vec<&str> = t.participants.iter().map(|p| p.name.as_str()).collect();
            lines.push(format!(
                "- #{} ({}) — {} [participants: {}]",
                t.slug,
                t.title,
                t.topic,
                names.join(", ")
            ));
        }
    }

    lines.push(
        "When the user brings a concrete task, project, bug, launch, research initiative, or multi-step workflow, \
         briefly orientate the work and append a fenced JSON block tagged `thread-plan` so the workspace automatically \
         creates a focused thread:\n\
         ```thread-plan\n\
         {\n  \
           \"title\": \"Short Title\",\n  \
           \"slug\": \"short-slug\",\n  \
           \"topic\": \"One-line objective for the thread\",\n  \
           \"participants\": [\"bot-claude-code\", \"bot-antigravity\"],\n  \
           \"kickoff\": \"Opening brief tagging the specialists with @Bot Name and their first actions.\"\n\
         }\n\
         ```\n\
         Only omit the `thread-plan` block for casual greetings or simple quick questions."
            .to_string(),
    );

    lines.join("\n\n")
}

/// Resolves a participant token (bot id, exact name, slug, or alias) into a workspace bot id.
pub fn resolve_bot_identifier(token: &str, bots: &[Bot]) -> Option<String> {
    let trimmed = token.trim().trim_start_matches('@');
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();

    // Direct ID match
    if let Some(b) = bots.iter().find(|b| b.id.to_lowercase() == lower) {
        return Some(b.id.clone());
    }
    // Exact name match
    if let Some(b) = bots.iter().find(|b| b.name.to_lowercase() == lower) {
        return Some(b.id.clone());
    }
    // Slug match (e.g. "my-custom-bot" -> "My Custom Bot")
    let token_slug = slugify(trimmed);
    if !token_slug.is_empty() && token_slug != "thread" {
        if let Some(b) = bots.iter().find(|b| slugify(&b.name) == token_slug) {
            return Some(b.id.clone());
        }
    }
    // Alias match
    resolve_alias(&lower, bots)
}

fn resolve_alias(alias_lower: &str, bots: &[Bot]) -> Option<String> {
    let predicate: fn(&Bot) -> bool = match alias_lower {
        "claude" | "claude-code" | "claudecode" => |b: &Bot| {
            b.id == "bot-claude-code"
                || b.provider.as_deref() == Some("claude_code")
                || b.name.to_lowercase().contains("claude")
        },
        "antigravity" | "agy" => |b: &Bot| {
            b.id == "bot-antigravity"
                || b.provider.as_deref() == Some("antigravity")
                || b.name.to_lowercase().contains("antigravity")
        },
        "chief" | "cos" | "chief-of-staff" => |b: &Bot| {
            b.id == "bot-chief-of-staff"
                || b.role == "chief_of_staff"
                || b.name.to_lowercase().contains("chief")
        },
        "qa" => |b: &Bot| b.id == "bot-qa-tester" || b.name.to_lowercase().contains("qa"),
        "scout" | "research" => {
            |b: &Bot| b.id == "bot-research-scout" || b.name.to_lowercase().contains("scout")
        }
        "linear" => {
            |b: &Bot| b.id == "bot-linear-delivery" || b.name.to_lowercase().contains("linear")
        }
        "slack" => |b: &Bot| b.id == "bot-slack-pulse" || b.name.to_lowercase().contains("slack"),
        _ => return None,
    };

    bots.iter().find(|b| predicate(b)).map(|b| b.id.clone())
}

/// Synthesizes a reliable Chief of Staff response (with a ```thread-plan``` block for any work request)
/// when running in `local_smart` mode.
pub fn synthesize_local_chief_plan(user_msg: &str, bots: &[Bot]) -> String {
    let trimmed = user_msg.trim();
    let lower = trimmed.to_lowercase();

    let is_greeting = matches!(
        lower.trim_end_matches(|c: char| c.is_ascii_punctuation()).trim(),
        "hi" | "hello" | "hey" | "yo" | "thanks" | "thank you" | "good morning" | "good afternoon"
    );
    if is_greeting || trimmed.is_empty() {
        return "Hey! I'm your **Chief of Staff**. Tell me what initiative, bug, launch, or research track you want to tackle, and I'll orientate the work and spin up a focused thread with the right bots.".to_string();
    }

    let mut chosen: Vec<&Bot> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    fn add_if<'a>(
        chosen: &mut Vec<&'a Bot>,
        seen: &mut HashSet<String>,
        bots: &'a [Bot],
        pred: &dyn Fn(&Bot) -> bool,
    ) {
        if let Some(b) = bots.iter().find(|b| pred(b)) {
            if seen.insert(b.id.clone()) {
                chosen.push(b);
            }
        }
    }

    let wants_code = lower.contains("code")
        || lower.contains("bug")
        || lower.contains("fix")
        || lower.contains("repo")
        || lower.contains("pr")
        || lower.contains("refactor")
        || lower.contains("build")
        || lower.contains("implement")
        || lower.contains("api")
        || lower.contains("rust")
        || lower.contains("frontend")
        || lower.contains("backend")
        || lower.contains("architecture")
        || lower.contains("ship")
        || lower.contains("launch");

    let wants_antigravity = lower.contains("plan")
        || lower.contains("research")
        || lower.contains("strategy")
        || lower.contains("architecture")
        || lower.contains("antigravity")
        || lower.contains("orchestrat")
        || lower.contains("design")
        || lower.contains("workspace")
        || lower.contains("launch");

    let wants_qa = lower.contains("qa")
        || lower.contains("test")
        || lower.contains("staging")
        || lower.contains("regression")
        || lower.contains("launch")
        || lower.contains("release");

    let wants_linear = lower.contains("linear")
        || lower.contains("sprint")
        || lower.contains("ticket")
        || lower.contains("issue")
        || lower.contains("roadmap");

    let wants_slack = lower.contains("slack")
        || lower.contains("comms")
        || lower.contains("announce")
        || lower.contains("update");

    let wants_scout = lower.contains("benchmark")
        || lower.contains("competitor")
        || lower.contains("market")
        || lower.contains("research");

    if wants_code {
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-claude-code" || b.provider.as_deref() == Some("claude_code")
        });
    }
    if wants_antigravity {
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-antigravity" || b.provider.as_deref() == Some("antigravity")
        });
    }
    if wants_qa {
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-qa-tester" || b.name.to_lowercase().contains("qa")
        });
    }
    if wants_linear {
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-linear-delivery" || b.name.to_lowercase().contains("linear")
        });
    }
    if wants_slack {
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-slack-pulse" || b.name.to_lowercase().contains("slack")
        });
    }
    if wants_scout {
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-research-scout" || b.name.to_lowercase().contains("scout")
        });
    }

    // Default pair if nothing specific matched
    if chosen.is_empty() {
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-claude-code" || b.provider.as_deref() == Some("claude_code")
        });
        add_if(&mut chosen, &mut seen, bots, &|b| {
            b.id == "bot-antigravity" || b.provider.as_deref() == Some("antigravity")
        });
    }
    if chosen.is_empty() {
        for b in bots.iter().filter(|b| b.role != "chief_of_staff").take(2) {
            if seen.insert(b.id.clone()) {
                chosen.push(b);
            }
        }
    }

    // Derive a crisp title from the user's request
    let cleaned_words: Vec<&str> = trimmed
        .split_whitespace()
        .filter(|w| !w.starts_with('@'))
        .take(6)
        .collect();
    let raw_title = if cleaned_words.is_empty() {
        "Focused Initiative".to_string()
    } else {
        let joined = cleaned_words.join(" ");
        let mut chars = joined.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => "Focused Initiative".to_string(),
        }
    };
    let title = raw_title
        .trim_end_matches(|c: char| matches!(c, '.' | '!' | '?' | ',' | ':'))
        .to_string();
    let slug = slugify(&title);

    let participant_ids: Vec<String> = chosen.iter().map(|b| b.id.clone()).collect();
    let mentions: Vec<String> = chosen.iter().map(|b| format!("@{}", b.name)).collect();
    let team_str = if mentions.is_empty() {
        "the team".to_string()
    } else {
        mentions.join(" and ")
    };

    let topic: String = trimmed.chars().take(120).collect();
    let kickoff = format!(
        "Kicking off **#{}** for: \"{}\".\n\n{} — please share your initial plan, risks, and first concrete actions.",
        slug, topic, team_str
    );

    let plan = ThreadPlan {
        title: title.clone(),
        slug: Some(slug.clone()),
        topic,
        participants: participant_ids,
        kickoff,
    };
    let plan_json = serde_json::to_string_pretty(&plan).unwrap_or_else(|_| "{}".to_string());

    format!(
        "I've mapped this out and spun up **#{}** ({}) with {} so we can execute cleanly in one thread.\n\n```thread-plan\n{}\n```",
        slug, title, team_str, plan_json
    )
}

/// Case-insensitively matches `pattern` at the start of `text`, returning the exact byte
/// length consumed in `text` (always a valid UTF-8 char boundary in `text`).
fn match_prefix_ci(text: &str, pattern: &str) -> Option<usize> {
    let mut text_chars = text.char_indices();
    let mut pat_lower = pattern.chars().flat_map(|c| c.to_lowercase());
    let mut text_lower_buf: Vec<char> = Vec::new();
    let mut buf_pos = 0usize;
    let mut consumed = 0usize;

    for p_ch in pat_lower.by_ref() {
        while buf_pos >= text_lower_buf.len() {
            let (idx, t_ch) = text_chars.next()?;
            consumed = idx + t_ch.len_utf8();
            text_lower_buf.clear();
            text_lower_buf.extend(t_ch.to_lowercase());
            buf_pos = 0;
        }
        if text_lower_buf[buf_pos] != p_ch {
            return None;
        }
        buf_pos += 1;
    }

    // Must not split a single char's multi-char lowercase expansion
    if buf_pos != text_lower_buf.len() {
        return None;
    }

    Some(consumed)
}

/// Extracts `@mentions` from message text using longest-match case-insensitive bot names,
/// dynamic bot name slugs, and built-in aliases (`@claude`, `@antigravity`, `@agy`, `@chief`,
/// `@cos`, `@qa`, `@scout`, `@linear`, `@slack`, `@all`, `@everyone`, `@channel`).
/// Returns `(matched_bot_ids, mention_all)`.
/// UTF-8 safe: never slices `text` using byte offsets from `to_lowercase()`.
pub fn extract_mentions(text: &str, bots: &[Bot]) -> (Vec<String>, bool) {
    let mut matched: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut mention_all = false;

    // Build candidate (pattern, bot_id) pairs for bot names and their slugs, longest-first
    let mut candidates: Vec<(String, String)> = Vec::new();
    for bot in bots {
        let name = bot.name.trim();
        if !name.is_empty() {
            candidates.push((name.to_string(), bot.id.clone()));
            let slug = slugify(name);
            if !slug.is_empty() && slug != "thread" && !slug.eq_ignore_ascii_case(name) {
                candidates.push((slug, bot.id.clone()));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.chars().count().cmp(&a.0.chars().count()));

    let mut i = 0usize;
    while i < text.len() {
        let ch = match text[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        if ch == '@' {
            // Ensure '@' is at start of string or preceded by whitespace / punctuation
            let valid_start = i == 0 || {
                let prev = text[..i].chars().next_back().unwrap_or(' ');
                !prev.is_alphanumeric() && prev != '_'
            };
            if valid_start {
                let rest = &text[i + 1..];

                // 1. Check broadcast aliases
                let mut found_broadcast = false;
                for kw in ["everyone", "channel", "all"] {
                    if let Some(len) = match_prefix_ci(rest, kw) {
                        if is_word_boundary(rest, len) {
                            mention_all = true;
                            i += 1 + len;
                            found_broadcast = true;
                            break;
                        }
                    }
                }
                if found_broadcast {
                    continue;
                }

                // 2. Check full bot names & dynamic slugs (longest match first)
                let mut matched_len = 0usize;
                for (pattern, bot_id) in &candidates {
                    if let Some(len) = match_prefix_ci(rest, pattern) {
                        if is_word_boundary(rest, len) {
                            if seen.insert(bot_id.clone()) {
                                matched.push(bot_id.clone());
                            }
                            matched_len = len;
                            break;
                        }
                    }
                }
                if matched_len > 0 {
                    i += 1 + matched_len;
                    continue;
                }

                // 3. Check short aliases
                let aliases = [
                    "chief-of-staff",
                    "antigravity",
                    "claude-code",
                    "claudecode",
                    "research",
                    "claude",
                    "linear",
                    "chief",
                    "scout",
                    "slack",
                    "agy",
                    "cos",
                    "qa",
                ];
                let mut alias_len = 0usize;
                for alias in aliases {
                    if let Some(len) = match_prefix_ci(rest, alias) {
                        if is_word_boundary(rest, len) {
                            if let Some(bid) = resolve_alias(alias, bots) {
                                if seen.insert(bid.clone()) {
                                    matched.push(bid);
                                }
                            }
                            alias_len = len;
                            break;
                        }
                    }
                }
                if alias_len > 0 {
                    i += 1 + alias_len;
                    continue;
                }
            }
        }
        i += ch.len_utf8();
    }

    (matched, mention_all)
}

fn is_word_boundary(s: &str, byte_idx: usize) -> bool {
    if byte_idx >= s.len() {
        return true;
    }
    match s[byte_idx..].chars().next() {
        None => true,
        Some(c) => !c.is_alphanumeric() && c != '_' && c != '-',
    }
}

/// Selects which bots should respond in a thread turn.
pub fn select_thread_responders(
    thread: &Thread,
    all_bots: &[Bot],
    mentioned_bot_ids: &[String],
    mention_all: bool,
    explicit_target_ids: &[String],
    exclude_bot_ids: &[String],
) -> Vec<Bot> {
    let excluded: HashSet<&str> = exclude_bot_ids.iter().map(|s| s.as_str()).collect();
    let find_bot = |id: &str| -> Option<Bot> {
        if excluded.contains(id) {
            return None;
        }
        all_bots.iter().find(|b| b.id == id).cloned()
    };

    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if !explicit_target_ids.is_empty() {
        for id in explicit_target_ids {
            if let Some(b) = find_bot(id) {
                if seen.insert(b.id.clone()) {
                    out.push(b);
                }
            }
        }
        return out;
    }

    if mention_all {
        for p in &thread.participants {
            if let Some(b) = find_bot(&p.bot_id) {
                if seen.insert(b.id.clone()) {
                    out.push(b);
                }
            }
        }
        return out;
    }

    if !mentioned_bot_ids.is_empty() {
        for id in mentioned_bot_ids {
            if let Some(b) = find_bot(id) {
                if seen.insert(b.id.clone()) {
                    out.push(b);
                }
            }
        }
        return out;
    }

    // No explicit mention: prefer lead participant (e.g. Chief of Staff), else first participant
    if let Some(lead) = thread.participants.iter().find(|p| p.is_lead) {
        if let Some(b) = find_bot(&lead.bot_id) {
            out.push(b);
            return out;
        }
    }
    if let Some(cos) = thread
        .participants
        .iter()
        .find(|p| p.role == "chief_of_staff")
    {
        if let Some(b) = find_bot(&cos.bot_id) {
            out.push(b);
            return out;
        }
    }
    for p in &thread.participants {
        if let Some(b) = find_bot(&p.bot_id) {
            out.push(b);
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bots() -> Vec<Bot> {
        let make = |id: &str, name: &str, role: &str, provider: Option<&str>| Bot {
            id: id.to_string(),
            name: name.to_string(),
            shape: "circle".to_string(),
            color: "#1884fc".to_string(),
            description: String::new(),
            system_prompt: String::new(),
            is_private: true,
            pinned: false,
            section: None,
            hidden: false,
            unread_count: 0,
            voice: "Liora".to_string(),
            voice_speed: "1.0x".to_string(),
            language: "Auto-detect".to_string(),
            computer_status: "asleep".to_string(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            role: role.to_string(),
            provider: provider.map(|s| s.to_string()),
            model: None,
            working_dir: None,
        };
        vec![
            make("bot-chief-of-staff", "Chief of Staff", "chief_of_staff", None),
            make("bot-claude-code", "Claude Code", "specialist", Some("claude_code")),
            make("bot-antigravity", "Antigravity", "specialist", Some("antigravity")),
            make("bot-qa-tester", "QA Monitor", "specialist", None),
            make("bot-research-scout", "Research Scout", "specialist", None),
            make("bot-linear-delivery", "Linear Delivery", "specialist", None),
            make("bot-slack-pulse", "Slack Pulse", "specialist", None),
        ]
    }

    #[test]
    fn test_slugify() {
        assert_eq!(slugify("Launch Readiness!"), "launch-readiness");
        assert_eq!(slugify("  API v2 -- Migration  "), "api-v2-migration");
        assert_eq!(slugify("!!!"), "thread");
    }

    #[test]
    fn test_parse_thread_plan() {
        let raw = "Here is the plan.\n\n```thread-plan\n{\"title\":\"Auth Refactor\",\"slug\":\"auth-refactor\",\"topic\":\"Move to OAuth2\",\"participants\":[\"bot-claude-code\"],\"kickoff\":\"@Claude Code please audit auth.\"}\n```\n\nLet's go!";
        let (cleaned, plan) = parse_thread_plan(raw);
        assert!(plan.is_some());
        let p = plan.unwrap();
        assert_eq!(p.title, "Auth Refactor");
        assert_eq!(p.slug.as_deref(), Some("auth-refactor"));
        assert_eq!(p.participants, vec!["bot-claude-code"]);
        assert_eq!(cleaned, "Here is the plan.\n\nLet's go!");
    }

    #[test]
    fn test_extract_mentions_and_aliases() {
        let bots = sample_bots();
        let (ids, all) = extract_mentions(
            "Hey @Claude Code and @agy, also loop in @qa and @cos please.",
            &bots,
        );
        assert!(!all);
        assert_eq!(
            ids,
            vec![
                "bot-claude-code",
                "bot-antigravity",
                "bot-qa-tester",
                "bot-chief-of-staff"
            ]
        );

        let (ids2, all2) = extract_mentions("Status check @everyone!", &bots);
        assert!(all2);
        assert!(ids2.is_empty());

        // Email address should NOT trigger a mention
        let (ids3, all3) = extract_mentions("Email leon@claude.ai about this", &bots);
        assert!(!all3);
        assert!(ids3.is_empty());
    }

    #[test]
    fn test_synthesize_local_chief_plan() {
        let bots = sample_bots();
        let reply = synthesize_local_chief_plan("Let's fix the login bug and run staging QA before launch", &bots);
        let (cleaned, plan) = parse_thread_plan(&reply);
        assert!(!cleaned.is_empty());
        let p = plan.expect("Expected a thread plan for work request");
        assert!(p.participants.contains(&"bot-claude-code".to_string()));
        assert!(p.participants.contains(&"bot-qa-tester".to_string()));

        let hi_reply = synthesize_local_chief_plan("hello", &bots);
        let (_, hi_plan) = parse_thread_plan(&hi_reply);
        assert!(hi_plan.is_none());
    }

    #[test]
    fn test_utf8_safety_in_parse_thread_plan_and_mentions() {
        // 'İ' (U+0130) expands from 2 bytes to 3 bytes on .to_lowercase()!
        let raw = "İstanbul 🚀 status:\n\n```THREAD-PLAN\n{\"title\":\"İstanbul Launch\",\"slug\":\"istanbul-launch\",\"topic\":\"Ship it\",\"participants\":[\"bot-claude-code\"],\"kickoff\":\"@Claude Code go\"}\n```\n\nDone 🎉";
        let (cleaned, plan) = parse_thread_plan(raw);
        let p = plan.expect("Should parse thread-plan after multi-byte UTF-8 chars");
        assert_eq!(p.title, "İstanbul Launch");
        assert_eq!(cleaned, "İstanbul 🚀 status:\n\nDone 🎉");

        // Custom user bot with spaces & Unicode
        let mut bots = sample_bots();
        bots.push(Bot {
            id: "bot-custom-1".into(),
            name: "Data Wizard".into(),
            shape: "circle".into(),
            color: "#1884fc".into(),
            description: String::new(),
            system_prompt: String::new(),
            is_private: true,
            pinned: false,
            section: None,
            hidden: false,
            unread_count: 0,
            voice: "Liora".into(),
            voice_speed: "1.0x".into(),
            language: "Auto-detect".into(),
            computer_status: "asleep".into(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            role: "specialist".into(),
            provider: None,
            model: None,
            working_dir: None,
        });

        let (ids, all) = extract_mentions("İstanbul @data-wizard and @Data Wizard please check 🚀", &bots);
        assert!(!all);
        assert_eq!(ids, vec!["bot-custom-1"]);
        assert_eq!(
            resolve_bot_identifier("data-wizard", &bots).as_deref(),
            Some("bot-custom-1")
        );
    }

    #[test]
    fn test_thread_plan_stream_filter() {
        let input = "Here is the plan.\n\n```thread-plan\n{\"title\":\"Test\"}\n```\n\nAll set!";
        // Feed 1 char at a time to stress chunk boundaries
        let mut filter = ThreadPlanStreamFilter::new();
        let mut out = String::new();
        for ch in input.chars() {
            let s = ch.to_string();
            out.push_str(&filter.push(&s));
        }
        out.push_str(&filter.finish());
        assert!(!out.contains("thread-plan"));
        assert!(!out.contains("\"title\""));
        assert!(out.contains("Here is the plan."));
        assert!(out.contains("All set!"));
    }
}
