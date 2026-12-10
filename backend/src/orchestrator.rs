use crate::models::{Bot, ContextRef, Team, Thread, ThreadDecision, ThreadMessage, WorkflowTask};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExtractedDecision {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub refines_layer: Option<String>,
    #[serde(default)]
    pub refines_section: Option<String>,
    #[serde(default)]
    pub proposed_change: Option<String>,
}

pub fn normalize_decision_category(raw: Option<&str>) -> Option<String> {
    let val = raw.map(str::trim).filter(|s| !s.is_empty())?.to_ascii_lowercase();
    match val.as_str() {
        "technical" | "tech" | "architecture" | "eng" | "engineering" => Some("technical".to_string()),
        "product" | "ux" | "design" | "scope" => Some("product".to_string()),
        _ => None,
    }
}

pub fn normalize_refines_layer(raw: Option<&str>) -> Option<String> {
    let val = raw.map(str::trim).filter(|s| !s.is_empty())?.to_ascii_lowercase();
    match val.as_str() {
        "goal" => Some("goal".to_string()),
        "product" => Some("product".to_string()),
        "technical" | "tech" => Some("technical".to_string()),
        _ => None,
    }
}

pub fn classify_decision_category(title: &str, summary: &str, explicit: Option<&str>) -> String {
    if let Some(norm) = normalize_decision_category(explicit) {
        return norm;
    }
    let combined = format!("{} {}", title.to_ascii_lowercase(), summary.to_ascii_lowercase());
    let tech_keywords = [
        "api",
        "schema",
        "database",
        "sqlite",
        "postgres",
        "migration",
        "architecture",
        "cache",
        "storage",
        "localstorage",
        "endpoint",
        "auth",
        "security",
        "token",
        "websocket",
        "sse",
        "polling",
        "concurrency",
        "async",
        "performance",
        "bundle",
        "dependency",
        "library",
        "framework",
        "backend",
        "frontend",
        "refactor",
        "protocol",
        "interval",
        "date.now",
        "drift",
        "query",
        "index",
        "route",
        "sync",
        "persistence",
    ];
    if tech_keywords.iter().any(|kw| combined.contains(kw)) {
        "technical".to_string()
    } else {
        "product".to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GoalTaskDraft {
    pub title: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

impl<'de> Deserialize<'de> for GoalTaskDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum GoalTaskDraftInput {
            Title(String),
            Object {
                title: String,
                #[serde(default, alias = "owner_bot_name", alias = "assignee")]
                owner: Option<String>,
                #[serde(default)]
                status: Option<String>,
            },
        }

        match GoalTaskDraftInput::deserialize(deserializer)? {
            GoalTaskDraftInput::Title(title) => Ok(GoalTaskDraft {
                title,
                owner: None,
                status: None,
            }),
            GoalTaskDraftInput::Object {
                title,
                owner,
                status,
            } => Ok(GoalTaskDraft {
                title,
                owner,
                status,
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TaskUpdatePayload {
    #[serde(default)]
    pub replace: bool,
    #[serde(default)]
    pub tasks: Vec<GoalTaskDraft>,
}

pub const MAX_WORKFLOW_TASKS: usize = 24;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalAssessment {
    #[serde(default)]
    pub thread_title: Option<String>,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub context_summary: String,
    #[serde(default)]
    pub difficulty: String, // "simple" | "moderate" | "complex"
    #[serde(default)]
    pub risk: String, // "low" | "medium" | "high"
    #[serde(default)]
    pub needs_grill: bool,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub recommended_team: Option<String>,
    #[serde(default)]
    pub recommended_agents: Vec<String>,
    #[serde(default)]
    pub grill_questions: Vec<ExtractedDecision>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub tasks: Vec<GoalTaskDraft>,
    #[serde(default)]
    pub swarm_suggestion: Option<crate::models::SwarmSuggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusUpdateSignal {
    pub status: String,  // "in_progress" | "completed" | "blocked" | "info"
    pub summary: String, // crisp 1-line summary (<= 220 chars), markdown-stripped
}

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

pub fn derive_thread_slug(title: &str) -> String {
    const MAX_WORDS: usize = 5;
    const MAX_LEN: usize = 36;
    let base = slugify(title);
    let mut out = String::new();
    for (idx, part) in base.split('-').filter(|p| !p.is_empty()).enumerate() {
        if idx >= MAX_WORDS {
            break;
        }
        let extra = if out.is_empty() {
            part.len()
        } else {
            part.len() + 1
        };
        if out.len() + extra > MAX_LEN {
            if out.is_empty() {
                out.push_str(&part[..part.len().min(MAX_LEN)]);
            }
            break;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(part);
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "thread".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_title_text(raw: &str) -> String {
    let stripped = strip_markdown_inline(raw);
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut s = collapsed.trim().to_string();
    loop {
        let next = s
            .trim()
            .trim_start_matches(['#', '-', '*', '•', '"', '\'', '`', '“', '‘'])
            .trim_end_matches(['"', '\'', '`', '”', '’', '.', ',', ';', ':', '-', '—', '–'])
            .trim()
            .to_string();
        if next.len() == s.len() {
            break;
        }
        s = next;
    }
    s
}

fn trim_words_to_limit(text: &str, max_chars: usize, max_words: Option<usize>) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return String::new();
    }
    let mut selected: Vec<&str> = Vec::new();
    let mut char_len = 0usize;
    let mut truncated = false;
    for (idx, word) in words.iter().enumerate() {
        if let Some(limit) = max_words {
            if idx >= limit {
                truncated = true;
                break;
            }
        }
        let w_chars = word.chars().count();
        let next_len = if selected.is_empty() {
            w_chars
        } else {
            char_len + 1 + w_chars
        };
        if next_len > max_chars {
            if selected.is_empty() {
                let clipped: String = word.chars().take(max_chars).collect();
                return clipped
                    .trim_end_matches(['.', ',', ';', ':', '-', '—', '–'])
                    .to_string();
            }
            truncated = true;
            break;
        }
        selected.push(word);
        char_len = next_len;
    }

    if truncated {
        while selected.len() > 1 {
            let last = selected[selected.len() - 1]
                .trim_end_matches(['.', ',', ';', ':', '-', '—', '–'])
                .to_ascii_lowercase();
            if matches!(
                last.as_str(),
                "and" | "or" | "with" | "for" | "in" | "on" | "to" | "of" | "the" | "a" | "an" | "via"
            ) {
                selected.pop();
            } else {
                break;
            }
        }
    }

    selected
        .join(" ")
        .trim_end_matches(['.', ',', ';', ':', '-', '—', '–'])
        .trim()
        .to_string()
}

fn capitalize_first_letter(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    for ch in first.to_uppercase() {
        out.push(ch);
    }
    out.push_str(chars.as_str());
    out
}

fn strip_leading_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() || !s.is_char_boundary(prefix.len()) {
        return None;
    }
    if s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn strip_trailing_qualifier(clause: &str) -> &str {
    let lower = clause.to_ascii_lowercase();
    let has_repo_or_file_cue = [
        ".html",
        ".js",
        ".ts",
        ".tsx",
        ".svelte",
        ".rs",
        ".py",
        ".go",
        ".json",
        ".md",
        "/",
        "repo",
        "codebase",
        "project",
        "workspace",
        "attached",
    ]
    .iter()
    .any(|cue| lower.contains(cue));

    let is_long = clause.chars().count() > 36;
    if !is_long && !has_repo_or_file_cue {
        return clause;
    }

    let mut best_cut: Option<usize> = None;
    for marker in [" in ", " for "] {
        let mut search_from = 0usize;
        while let Some(rel) = find_ascii_ci(&clause[search_from..], marker.as_bytes()) {
            let pos = search_from + rel;
            let prefix = clause[..pos].trim();
            if prefix.split_whitespace().count() >= 2 && prefix.chars().count() >= 8 {
                best_cut = Some(match best_cut {
                    Some(existing) => existing.min(pos),
                    None => pos,
                });
                break;
            }
            search_from = pos + marker.len();
        }
    }

    if let Some(cut) = best_cut {
        clause[..cut].trim()
    } else {
        clause
    }
}

/// Derives a crisp, sidebar-friendly thread title (<= 48 chars) from an optional
/// explicit title (from Chief of Staff's `goal-assessment`) or the workflow Goal text.
pub fn derive_thread_title_from_goal(explicit_title: Option<&str>, goal: &str) -> Option<String> {
    const MAX_TITLE_CHARS: usize = 48;

    if let Some(raw_explicit) = explicit_title {
        let cleaned = sanitize_title_text(raw_explicit);
        if !cleaned.is_empty() {
            let trimmed = trim_words_to_limit(&cleaned, MAX_TITLE_CHARS, None);
            if !trimmed.is_empty() {
                return Some(capitalize_first_letter(&trimmed));
            }
        }
    }

    let cleaned_goal = sanitize_title_text(goal);
    if cleaned_goal.is_empty() {
        return None;
    }

    // Take the first concise sentence/clause
    let mut clause = cleaned_goal.as_str();
    for sep in [". ", "; ", " — ", " – ", " - "] {
        if let Some(pos) = clause.find(sep) {
            let head = clause[..pos].trim();
            if head.split_whitespace().count() >= 2 {
                clause = head;
            }
        }
    }
    if let Some(pos) = clause.find(" (") {
        let head = clause[..pos].trim();
        if head.split_whitespace().count() >= 2 {
            clause = head;
        }
    }

    // Strip leading filler phrases (longest first, iteratively)
    const FILLER_PREFIXES: &[&str] = &[
        "deliver and verify ",
        "build and verify ",
        "implement and test ",
        "implement and verify ",
        "create and verify ",
        "design and build ",
        "implement ",
        "deliver ",
        "build ",
        "create ",
        "add ",
        "fix ",
        "update ",
        "make ",
        "a ",
        "an ",
        "the ",
    ];
    loop {
        let mut stripped_any = false;
        for prefix in FILLER_PREFIXES {
            if let Some(rest) = strip_leading_ci(clause, prefix) {
                let rest = rest.trim();
                if !rest.is_empty() {
                    clause = rest;
                    stripped_any = true;
                    break;
                }
            }
        }
        if !stripped_any {
            break;
        }
    }

    clause = strip_trailing_qualifier(clause);
    let trimmed = trim_words_to_limit(clause, MAX_TITLE_CHARS, Some(6));
    if trimmed.is_empty() {
        None
    } else {
        Some(capitalize_first_letter(&trimmed))
    }
}

pub fn is_generic_thread_title(title: &str) -> bool {
    let norm = title.trim().trim_start_matches('#').trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "" | "new thread"
            | "untitled"
            | "untitled thread"
            | "general"
            | "thread"
            | "quick team task"
            | "quick task"
            | "new chat"
            | "new task"
    )
}

/// Decides whether a main thread's title & slug should be auto-updated when its
/// workflow Goal is defined or refined, while safeguarding explicit manual renames.
pub fn plan_thread_title_update_for_goal(
    thread: &Thread,
    prev_goal: Option<&str>,
    prev_auto_title: Option<&str>,
    explicit_title: Option<&str>,
    new_goal: &str,
) -> Option<(String, String)> {
    if thread.parent_thread_id.is_some() || thread.decision_id.is_some() {
        return None;
    }
    let new_goal_trimmed = new_goal.trim();
    if new_goal_trimmed.is_empty() {
        return None;
    }
    let new_title = derive_thread_title_from_goal(explicit_title, new_goal_trimmed)?;
    let new_slug = derive_thread_slug(&new_title);

    let prev_goal_trimmed = prev_goal.map(str::trim).filter(|s| !s.is_empty());
    let current_title = thread.title.trim();
    let is_generic = is_generic_thread_title(current_title);

    let should_update = match prev_goal_trimmed {
        // Initial Goal definition: always update title & slug
        None => true,
        // Later Goal refinement: only update if goal/title changed AND the user hasn't
        // manually renamed the thread away from the prior auto-derived title or generic name.
        Some(pg) => {
            let goal_changed = !pg.eq_ignore_ascii_case(new_goal_trimmed);
            let explicit_changed = explicit_title
                .and_then(|et| derive_thread_title_from_goal(Some(et), new_goal_trimmed))
                .is_some_and(|t| !t.eq_ignore_ascii_case(current_title));
            if !goal_changed && !explicit_changed && !is_generic {
                false
            } else if is_generic || current_title.eq_ignore_ascii_case(pg) {
                true
            } else {
                let matches_prev_auto = prev_auto_title
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .is_some_and(|pa| {
                        current_title.eq_ignore_ascii_case(pa)
                            || derive_thread_slug(pa) == thread.slug
                    });
                let matches_prev_derived = derive_thread_title_from_goal(None, pg)
                    .is_some_and(|pd| {
                        current_title.eq_ignore_ascii_case(&pd)
                            || derive_thread_slug(&pd) == thread.slug
                    });
                matches_prev_auto || matches_prev_derived
            }
        }
    };

    if should_update {
        Some((new_title, new_slug))
    } else {
        None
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

fn normalize_difficulty(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "simple" | "easy" | "trivial" | "low" => "simple".to_string(),
        "complex" | "hard" | "high" => "complex".to_string(),
        _ => "moderate".to_string(),
    }
}

fn normalize_risk(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "low" => "low".to_string(),
        "high" | "critical" => "high".to_string(),
        _ => "medium".to_string(),
    }
}

pub fn is_complex_assessment(assessment: &GoalAssessment) -> bool {
    assessment.needs_grill
        || assessment.difficulty == "complex"
        || assessment.risk == "high"
        || !assessment.grill_questions.is_empty()
}

fn find_closing_fence_offset(body: &str, nested_aware: bool) -> Option<usize> {
    if !nested_aware {
        return body.find("```");
    }
    let mut depth = 1usize;
    let mut offset = 0usize;
    for chunk in body.split_inclusive('\n') {
        let trimmed = chunk.trim();
        if let Some(after) = trimmed.strip_prefix("```") {
            let tag = after.trim();
            if tag.is_empty() {
                if depth <= 1 {
                    return Some(offset);
                }
                depth -= 1;
            } else {
                depth += 1;
            }
        }
        offset += chunk.len();
    }
    // Fallback if model left a nested fence unclosed before EOF
    body.rfind("```")
}

fn extract_fenced_block_ci<'a>(
    raw: &'a str,
    tag_needle: &[u8],
    nested_aware: bool,
) -> Option<(usize, usize, &'a str)> {
    let fence_start = find_ascii_ci(raw, tag_needle)?;
    let after_tag = &raw[fence_start + tag_needle.len()..];
    let valid_boundary = after_tag
        .chars()
        .next()
        .map(|c| matches!(c, '\n' | '\r' | ' ' | '\t'))
        .unwrap_or(false);
    if !valid_boundary {
        return None;
    }
    let nl = after_tag.find('\n')?;
    let body_start = fence_start + tag_needle.len() + nl + 1;
    let body = &raw[body_start..];
    let close_rel = find_closing_fence_offset(body, nested_aware)?;
    let close_line_end = body[close_rel..]
        .find('\n')
        .map(|n| close_rel + n)
        .unwrap_or(close_rel + 3);
    let block_end = (body_start + close_line_end).min(raw.len());
    Some((fence_start, block_end, body[..close_rel].trim()))
}

fn remove_span(raw: &str, start: usize, end: usize) -> String {
    let before = raw[..start].trim_end();
    let after = raw[end..].trim_start();
    match (before.is_empty(), after.is_empty()) {
        (true, true) => String::new(),
        (false, true) => before.to_string(),
        (true, false) => after.to_string(),
        (false, false) => format!("{}\n\n{}", before, after),
    }
}

/// Extracts a fenced ```goal-assessment ... ``` JSON block from a lead bot response.
pub fn parse_goal_assessment(raw: &str) -> (String, Option<GoalAssessment>) {
    let Some((start, end, body)) = extract_fenced_block_ci(raw, b"```goal-assessment", false) else {
        return (raw.trim().to_string(), None);
    };
    let Ok(mut parsed) = serde_json::from_str::<GoalAssessment>(body) else {
        return (raw.trim().to_string(), None);
    };
    parsed.thread_title = parsed
        .thread_title
        .take()
        .map(|s| strip_markdown_inline(s.trim()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    parsed.goal = strip_markdown_inline(parsed.goal.trim());
    parsed.context_summary = parsed.context_summary.trim().to_string();
    parsed.difficulty = normalize_difficulty(&parsed.difficulty);
    parsed.risk = normalize_risk(&parsed.risk);
    parsed.rationale = parsed.rationale.trim().to_string();
    parsed.recommended_team = parsed
        .recommended_team
        .take()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    parsed.recommended_agents = parsed
        .recommended_agents
        .into_iter()
        .map(|s| s.trim().trim_start_matches('@').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    parsed.tasks = clean_goal_task_drafts(parsed.tasks);
    parsed.swarm_suggestion = parsed.swarm_suggestion.take().and_then(|mut s| {
        if !s.recommended {
            return None;
        }
        s.reason = strip_markdown_inline(s.reason.trim());
        s.tracks = s
            .tracks
            .into_iter()
            .filter_map(|mut t| {
                t.title = strip_markdown_inline(t.title.trim());
                if t.title.is_empty() {
                    return None;
                }
                t.title = truncate_chars(&t.title, 120);
                t.scope = t
                    .scope
                    .map(|sc| sc.trim().to_string())
                    .filter(|sc| !sc.is_empty());
                t.model_tier = t
                    .model_tier
                    .map(|mt| mt.trim().to_ascii_lowercase())
                    .filter(|mt| !mt.is_empty());
                Some(t)
            })
            .collect();
        if s.tracks.len() < 2 {
            return None;
        }
        s.dismissed = false;
        s.accepted = false;
        Some(s)
    });
    if parsed.goal.is_empty() {
        return (raw.trim().to_string(), None);
    }
    (remove_span(raw, start, end), Some(parsed))
}

fn clean_goal_task_drafts(raw_tasks: Vec<GoalTaskDraft>) -> Vec<GoalTaskDraft> {
    raw_tasks
        .into_iter()
        .filter_map(|t| {
            let title = strip_markdown_inline(t.title.trim())
                .trim_matches(|c: char| matches!(c, '-' | '•' | '*' | ' '))
                .trim()
                .to_string();
            if title.is_empty() {
                return None;
            }
            let owner = t
                .owner
                .map(|o| o.trim().trim_start_matches('@').trim().to_string())
                .filter(|o| !o.is_empty());
            let status = t
                .status
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            Some(GoalTaskDraft {
                title: truncate_chars(&title, 120),
                owner,
                status,
            })
        })
        .collect()
}

pub fn normalize_workflow_task_status(raw: Option<&str>) -> String {
    match raw
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
        .unwrap_or("pending")
    {
        "in_progress" | "in-progress" | "in progress" | "working" | "active" | "started"
        | "start" => "in_progress".to_string(),
        "done" | "completed" | "complete" | "finished" => "done".to_string(),
        "needs_input" | "needs-input" | "needs input" | "blocked" | "waiting" => {
            "needs_input".to_string()
        }
        "failed" | "error" | "cancelled" | "canceled" => "failed".to_string(),
        _ => "pending".to_string(),
    }
}

fn resolve_task_owner(owner_hint: Option<&str>, bots: &[Bot]) -> (Option<String>, Option<String>) {
    let Some(raw) = owner_hint
        .map(|s| s.trim().trim_start_matches('@').trim())
        .filter(|s| !s.is_empty())
    else {
        return (None, None);
    };

    if let Some(bot_id) = resolve_bot_identifier(raw, bots) {
        if let Some(bot) = bots.iter().find(|b| b.id == bot_id) {
            return (Some(bot.id.clone()), Some(bot.name.clone()));
        }
    }

    let lower = raw.to_ascii_lowercase();
    if let Some(bot) = bots
        .iter()
        .find(|b| b.name.to_ascii_lowercase().contains(&lower))
    {
        return (Some(bot.id.clone()), Some(bot.name.clone()));
    }

    (None, Some(raw.to_string()))
}

fn next_workflow_task_id(existing: &[WorkflowTask]) -> String {
    let mut n = existing.len() + 1;
    loop {
        let candidate = format!("task-{n}");
        if !existing.iter().any(|t| t.id == candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Converts `GoalAssessment.tasks` into ordered `WorkflowTask`s, resolving owner bots
/// case-insensitively against `bots`. Falls back to synthesizing clean high-level
/// milestones tailored to the goal and `needs_grill` when the assessment omits `tasks`.
pub fn build_workflow_tasks_from_assessment(
    assessment: &GoalAssessment,
    bots: &[Bot],
) -> Vec<WorkflowTask> {
    let mut out: Vec<WorkflowTask> = Vec::new();
    let mut seen_titles: HashSet<String> = HashSet::new();

    for draft in clean_goal_task_drafts(assessment.tasks.clone()) {
        if out.len() >= MAX_WORKFLOW_TASKS {
            break;
        }
        let norm = draft.title.to_ascii_lowercase();
        if !seen_titles.insert(norm) {
            continue;
        }
        let (owner_bot_id, owner_bot_name) = resolve_task_owner(draft.owner.as_deref(), bots);
        let status = normalize_workflow_task_status(draft.status.as_deref());
        let id = next_workflow_task_id(&out);
        out.push(WorkflowTask {
            id,
            title: draft.title,
            status,
            owner_bot_id,
            owner_bot_name,
        });
    }

    if !out.is_empty() {
        return out;
    }

    let short_goal = derive_thread_title_from_goal(
        assessment.thread_title.as_deref(),
        &assessment.goal,
    )
    .unwrap_or_else(|| {
        let fallback = strip_markdown_inline(assessment.goal.trim());
        if fallback.is_empty() {
            "the goal".to_string()
        } else {
            truncate_chars(&fallback, 48)
        }
    });

    let tech_lead = match_tech_lead(bots);
    let builder = match_builder(bots);
    let qa = match_qa_reviewer(bots);

    let owner_tuple = |preferred: Option<&Bot>, fallback: Option<&Bot>, default_name: &str| {
        if let Some(b) = preferred.or(fallback) {
            (Some(b.id.clone()), Some(b.name.clone()))
        } else {
            (None, Some(default_name.to_string()))
        }
    };

    let needs_grill = is_complex_assessment(assessment);
    let drafts: Vec<(String, (Option<String>, Option<String>))> = if needs_grill {
        vec![
            (
                "Clarify key decisions & lock spec".to_string(),
                owner_tuple(tech_lead, builder, "Tech Lead"),
            ),
            (
                "Plan architecture & implementation steps".to_string(),
                owner_tuple(tech_lead, builder, "Tech Lead"),
            ),
            (
                format!("Implement {short_goal}"),
                owner_tuple(builder, tech_lead, "Builder"),
            ),
            (
                "Review & verify changes".to_string(),
                owner_tuple(qa, tech_lead, "QA Reviewer"),
            ),
        ]
    } else {
        vec![
            (
                format!("Plan approach for {short_goal}"),
                owner_tuple(tech_lead, builder, "Tech Lead"),
            ),
            (
                format!("Implement {short_goal}"),
                owner_tuple(builder, tech_lead, "Builder"),
            ),
            (
                "Verify & review outcome".to_string(),
                owner_tuple(qa, tech_lead, "QA Reviewer"),
            ),
        ]
    };

    for (title, (owner_bot_id, owner_bot_name)) in drafts {
        let id = next_workflow_task_id(&out);
        out.push(WorkflowTask {
            id,
            title,
            status: "pending".to_string(),
            owner_bot_id,
            owner_bot_name,
        });
    }

    out
}

/// Extracts an optional fenced ```task-updates ... ``` JSON block from a bot response,
/// returning `(cleaned_prose, Option<TaskUpdatePayload>)`.
/// Supports both:
/// - JSON array form: `[{"title": "...", "status": "...", "owner": "..."}]` (`replace: false`)
/// - JSON object form: `{"replace": true, "tasks": [{"title": "...", ...}]}`
pub fn parse_task_updates(raw: &str) -> (String, Option<TaskUpdatePayload>) {
    let Some((start, end, body)) = extract_fenced_block_ci(raw, b"```task-updates", false) else {
        return (raw.trim().to_string(), None);
    };

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawTaskUpdatesPayload {
        List(Vec<GoalTaskDraft>),
        Wrapped {
            #[serde(default)]
            replace: bool,
            #[serde(default)]
            tasks: Vec<GoalTaskDraft>,
        },
    }

    let Ok(parsed) = serde_json::from_str::<RawTaskUpdatesPayload>(body) else {
        return (raw.trim().to_string(), None);
    };

    let (replace, items) = match parsed {
        RawTaskUpdatesPayload::List(v) => (false, v),
        RawTaskUpdatesPayload::Wrapped { replace, tasks } => (replace, tasks),
    };
    let cleaned = clean_goal_task_drafts(items);
    let prose = remove_span(raw, start, end);
    if cleaned.is_empty() {
        (prose, None)
    } else {
        (
            prose,
            Some(TaskUpdatePayload {
                replace,
                tasks: cleaned,
            }),
        )
    }
}

fn find_matching_task_index(tasks: &[WorkflowTask], title: &str) -> Option<usize> {
    let ul = title.to_ascii_lowercase();
    tasks
        .iter()
        .position(|t| t.title.eq_ignore_ascii_case(title))
        .or_else(|| {
            if ul.chars().count() < 4 {
                return None;
            }
            tasks.iter().position(|t| {
                let tl = t.title.to_ascii_lowercase();
                tl.chars().count() >= 4
                    && (contains_whole_word_ci(&tl, &ul).is_some()
                        || contains_whole_word_ci(&ul, &tl).is_some())
            })
        })
}

/// Applies task updates by either replacing the list with concrete logical steps
/// (`payload.replace == true`, preserving `done` status for matching titles so progress
/// never regresses) or matching/updating/appending tasks (`payload.replace == false`).
pub fn apply_task_updates(
    tasks: &mut Vec<WorkflowTask>,
    payload: &TaskUpdatePayload,
    bots: &[Bot],
) {
    let cleaned = clean_goal_task_drafts(payload.tasks.clone());
    if cleaned.is_empty() {
        return;
    }

    if payload.replace {
        let prev = tasks.clone();
        let mut replaced: Vec<WorkflowTask> = Vec::new();
        let mut seen_titles: HashSet<String> = HashSet::new();

        for update in cleaned {
            if replaced.len() >= MAX_WORKFLOW_TASKS {
                break;
            }
            let norm = update.title.to_ascii_lowercase();
            if !seen_titles.insert(norm) {
                continue;
            }
            let prev_match = find_matching_task_index(&prev, &update.title).map(|i| &prev[i]);
            let resolved_owner = update
                .owner
                .as_deref()
                .map(|o| resolve_task_owner(Some(o), bots));
            let (owner_bot_id, owner_bot_name) = match resolved_owner {
                Some((id, name)) if id.is_some() || name.is_some() => (id, name),
                _ => prev_match
                    .map(|p| (p.owner_bot_id.clone(), p.owner_bot_name.clone()))
                    .unwrap_or((None, None)),
            };
            let status = if prev_match.map(|p| p.status == "done").unwrap_or(false) {
                "done".to_string()
            } else {
                normalize_workflow_task_status(update.status.as_deref())
            };
            let id = next_workflow_task_id(&replaced);
            replaced.push(WorkflowTask {
                id,
                title: update.title,
                status,
                owner_bot_id,
                owner_bot_name,
            });
        }

        if !replaced.is_empty() {
            *tasks = replaced;
        }
        return;
    }

    for update in cleaned {
        let matched_idx = find_matching_task_index(tasks, &update.title);

        let resolved_owner = update
            .owner
            .as_deref()
            .map(|o| resolve_task_owner(Some(o), bots));
        let normalized_status = update
            .status
            .as_deref()
            .map(|s| normalize_workflow_task_status(Some(s)));

        if let Some(idx) = matched_idx {
            if let Some(status) = normalized_status {
                tasks[idx].status = status;
            }
            if let Some((owner_id, owner_name)) = resolved_owner {
                if owner_id.is_some() || owner_name.is_some() {
                    tasks[idx].owner_bot_id = owner_id;
                    tasks[idx].owner_bot_name = owner_name;
                }
            }
        } else if tasks.len() < MAX_WORKFLOW_TASKS {
            let (owner_bot_id, owner_bot_name) = resolved_owner.unwrap_or((None, None));
            let id = next_workflow_task_id(tasks);
            tasks.push(WorkflowTask {
                id,
                title: update.title,
                status: normalized_status.unwrap_or_else(|| "pending".to_string()),
                owner_bot_id,
                owner_bot_name,
            });
        }
    }
}

fn is_planning_task(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    let is_impl_or_verify = lower.contains("implement")
        || lower.contains("build")
        || lower.contains("verify")
        || lower.contains("test")
        || lower.contains("qa");
    if is_impl_or_verify {
        return false;
    }
    lower.contains("plan ")
        || lower.starts_with("plan")
        || lower.contains("planning")
        || lower.contains("architecture")
        || lower.contains("design ")
        || lower.contains("define ")
        || lower.contains("scope")
}

fn is_coarse_milestone_task(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.starts_with("implement ")
        || lower.starts_with("review ")
        || lower.starts_with("verify ")
        || lower.starts_with("clarify ")
        || lower.starts_with("plan ")
}

/// Returns true when `tasks` is empty or still looks like coarse initial intake milestones
/// (no concrete implementation steps completed yet and list is small or milestone-level).
pub fn can_expand_coarse_tasks_from_plan(tasks: &[WorkflowTask]) -> bool {
    if tasks.is_empty() {
        return true;
    }
    let has_done_impl_task = tasks.iter().any(|t| {
        t.status == "done"
            && !is_decision_or_spec_task(&t.title)
            && !is_planning_task(&t.title)
    });
    if has_done_impl_task {
        return false;
    }
    tasks.len() <= 5
        || tasks.iter().all(|t| {
            is_decision_or_spec_task(&t.title)
                || is_planning_task(&t.title)
                || is_coarse_milestone_task(&t.title)
        })
}

/// Expands `tasks` with concrete logical steps extracted from a planner/implementer's
/// numbered plan while preserving any already-`done` decision/spec/planning steps at the top.
pub fn expand_workflow_tasks_from_plan_steps(
    tasks: &mut Vec<WorkflowTask>,
    steps: &[GoalTaskDraft],
    bots: &[Bot],
) {
    if steps.len() < 2 {
        return;
    }
    let mut combined: Vec<GoalTaskDraft> = Vec::new();
    for existing in tasks.iter() {
        if existing.status == "done"
            && (is_decision_or_spec_task(&existing.title) || is_planning_task(&existing.title))
        {
            combined.push(GoalTaskDraft {
                title: existing.title.clone(),
                owner: existing.owner_bot_name.clone(),
                status: Some("done".to_string()),
            });
        }
    }
    combined.extend(steps.iter().cloned());
    let payload = TaskUpdatePayload {
        replace: true,
        tasks: combined,
    };
    apply_task_updates(tasks, &payload, bots);
}

fn is_excluded_plan_heading(heading_norm: &str) -> bool {
    [
        "re-plan",
        "replan",
        "open decision",
        "open question",
        "question",
        "risk",
        "caveat",
        "assumption",
        "non-goal",
        "out of scope",
        "rollback",
        "reference",
        "verification command",
        "exact verification",
    ]
    .iter()
    .any(|kw| heading_norm.contains(kw))
}

fn is_plan_heading(heading_norm: &str) -> bool {
    if is_excluded_plan_heading(heading_norm) {
        return false;
    }
    [
        "plan",
        "step",
        "implementation",
        "task",
        "execution",
        "breakdown",
        "milestone",
        "checklist",
        "commit",
        "workstream",
        "action",
        "approach",
    ]
    .iter()
    .any(|kw| heading_norm.contains(kw))
}

fn parse_top_level_numbered_item(line: &str) -> Option<&str> {
    if line.starts_with("  ") || line.starts_with('\t') {
        return None;
    }
    let trimmed = line.trim_start();
    let digit_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len == 0 || digit_len > 2 {
        return None;
    }
    let after_digits = &trimmed[digit_len..];
    let rest = after_digits
        .strip_prefix(". ")
        .or_else(|| after_digits.strip_prefix(") "))
        .or_else(|| after_digits.strip_prefix(".\t"))
        .or_else(|| after_digits.strip_prefix(")\t"))?;
    let cleaned = rest.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn parse_step_heading(line: &str) -> Option<&str> {
    if line.starts_with("  ") || line.starts_with('\t') {
        return None;
    }
    let trimmed = line.trim_start();
    if !trimmed.starts_with('#') {
        return None;
    }
    let after_hashes = trimmed.trim_start_matches('#').trim();
    if let Some(after_step) = strip_leading_ci(after_hashes, "step ") {
        let digits = after_step.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && digits <= 2 {
            let rest = after_step[digits..]
                .trim_start()
                .trim_start_matches([':', '.', '-', '—', '–'])
                .trim();
            if !rest.is_empty() {
                return Some(rest);
            }
        }
    }
    let digits = after_hashes.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits <= 2 {
        let after_d = &after_hashes[digits..];
        if let Some(rest) = after_d
            .strip_prefix(". ")
            .or_else(|| after_d.strip_prefix(") "))
            .or_else(|| after_d.strip_prefix(": "))
        {
            let rest = rest.trim();
            if !rest.is_empty() {
                return Some(rest);
            }
        }
    }
    None
}

fn parse_plan_section_heading(line: &str) -> Option<String> {
    if line.starts_with("  ") || line.starts_with('\t') {
        return None;
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('#') {
        let clean = strip_markdown_inline(trimmed);
        let norm = clean.trim_end_matches(':').trim().to_ascii_lowercase();
        if !norm.is_empty() {
            return Some(norm);
        }
        return None;
    }
    // Standalone label ending with `:` (e.g. `**Re-plan if:**`, `Implementation Plan:`)
    if parse_top_level_numbered_item(line).is_none()
        && !trimmed.starts_with('-')
        && !trimmed.starts_with("•")
        && trimmed.chars().count() <= 80
    {
        let clean = strip_markdown_inline(trimmed);
        if clean.ends_with(':') {
            let norm = clean.trim_end_matches(':').trim().to_ascii_lowercase();
            if !norm.is_empty() && norm.split_whitespace().count() <= 8 {
                return Some(norm);
            }
        }
    }
    None
}

fn is_replan_trigger_line(raw_item: &str) -> bool {
    let lower = strip_markdown_inline(raw_item).to_ascii_lowercase();
    lower.starts_with("re-plan if") || lower.starts_with("replan if")
}

fn contains_whole_word_ci(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut search_from = 0usize;
    while let Some(rel) = find_ascii_ci(&haystack[search_from..], needle.as_bytes()) {
        let pos = search_from + rel;
        let end = pos + needle.len();
        let start_ok = pos == 0 || {
            let prev = haystack[..pos].chars().next_back().unwrap_or(' ');
            !prev.is_alphanumeric() && prev != '_'
        };
        let end_ok = end >= haystack.len() || {
            let next = haystack[end..].chars().next().unwrap_or(' ');
            !next.is_alphanumeric() && next != '_'
        };
        if start_ok && end_ok {
            return Some(pos);
        }
        search_from = pos + 1;
        while search_from < haystack.len() && !haystack.is_char_boundary(search_from) {
            search_from += 1;
        }
    }
    None
}

fn infer_step_owner(raw_item: &str, default_owner: Option<&str>, bots: &[Bot]) -> Option<String> {
    // 1. Explicit @BotName mentions take top priority
    let (mentions, _) = extract_mentions(raw_item, bots);
    if let Some(first_id) = mentions.first() {
        if let Some(bot) = bots.iter().find(|b| &b.id == first_id) {
            return Some(bot.name.clone());
        }
    }

    // 2. Explicit owner attribution patterns (parenthetical, bracketed, leading subject, trailing dash)
    let mut sorted_bots: Vec<&Bot> = bots.iter().filter(|b| !b.name.trim().is_empty()).collect();
    sorted_bots.sort_by(|a, b| b.name.chars().count().cmp(&a.name.chars().count()));

    let plain = strip_markdown_inline(raw_item);
    let plain_lower = plain.to_ascii_lowercase();
    for bot in &sorted_bots {
        let name = bot.name.trim();
        let name_lower = name.to_ascii_lowercase();
        let has_explicit_cue = plain_lower.contains(&format!("({name_lower})"))
            || plain_lower.contains(&format!("(owner: {name_lower})"))
            || plain_lower.contains(&format!("(assignee: {name_lower})"))
            || plain_lower.contains(&format!("[{name_lower}]"))
            || plain_lower.starts_with(&format!("{name_lower}:"))
            || plain_lower.starts_with(&format!("{name_lower} —"))
            || plain_lower.starts_with(&format!("{name_lower} -"))
            || plain_lower.starts_with(&format!("{name_lower} "))
            || plain_lower.ends_with(&format!("— {name_lower}"))
            || plain_lower.ends_with(&format!("– {name_lower}"))
            || plain_lower.ends_with(&format!("- {name_lower}"));
        if has_explicit_cue {
            return Some(name.to_string());
        }
    }

    // 3. Default owner (e.g., handoff recipient like Builder)
    if let Some(def) = default_owner.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(def.to_string());
    }

    // 4. Fallback whole-word bot name match anywhere in step when no default owner was given
    for bot in &sorted_bots {
        let name = bot.name.trim();
        if contains_whole_word_ci(&plain, name).is_some() {
            return Some(name.to_string());
        }
    }

    None
}

fn strip_generic_step_label_prefix(text: &str) -> &str {
    let trimmed = text.trim();
    for kw in ["step ", "commit ", "phase ", "task ", "part "] {
        if let Some(after_kw) = strip_leading_ci(trimmed, kw) {
            let digits = after_kw.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 {
                let mut rest = after_kw[digits..].trim_start();
                // Allow optional short tag like `(feat)` or `(test)` after commit/step number
                if rest.starts_with('(') {
                    if let Some(close) = rest.find(')') {
                        if close <= 16 {
                            rest = rest[close + 1..].trim_start();
                        }
                    }
                }
                let stripped = rest.trim_start_matches([':', '.', '-', '—', '–']).trim();
                return stripped;
            }
        }
    }
    trimmed
}

fn strip_trailing_owner_tags(text: &str, bots: &[Bot]) -> String {
    let mut s = text.trim().to_string();
    loop {
        let before = s.clone();
        // Strip trailing parentheticals like `(@Builder)`, `(QA Reviewer)`, `(owner: Builder)`
        if s.ends_with(')') {
            if let Some(open) = s.rfind('(') {
                let inner = s[open + 1..s.len() - 1].trim();
                let inner_clean = inner
                    .strip_prefix("owner:")
                    .or_else(|| inner.strip_prefix("Owner:"))
                    .or_else(|| inner.strip_prefix("assignee:"))
                    .or_else(|| inner.strip_prefix("Assignee:"))
                    .unwrap_or(inner)
                    .trim()
                    .trim_start_matches('@')
                    .trim();
                let is_bot_tag = bots
                    .iter()
                    .any(|b| b.name.trim().eq_ignore_ascii_case(inner_clean))
                    || matches!(
                        inner_clean.to_ascii_lowercase().as_str(),
                        "builder" | "tech lead" | "qa reviewer" | "qa" | "chief of staff" | "researcher"
                    );
                if is_bot_tag {
                    s = s[..open].trim().to_string();
                }
            }
        }
        // Strip trailing `— @BotName` / `- BotName`
        for sep in [" — ", " – ", " - "] {
            if let Some(pos) = s.rfind(sep) {
                let tail = s[pos + sep.len()..].trim().trim_start_matches('@').trim();
                let is_bot_tag = bots
                    .iter()
                    .any(|b| b.name.trim().eq_ignore_ascii_case(tail));
                if is_bot_tag && pos >= 4 {
                    s = s[..pos].trim().to_string();
                    break;
                }
            }
        }
        if s == before {
            break;
        }
    }
    s
}

fn strip_leading_owner_prefix(text: &str, bots: &[Bot]) -> String {
    let trimmed = text.trim();
    let without_at = trimmed.strip_prefix('@').unwrap_or(trimmed);
    for bot in bots {
        let name = bot.name.trim();
        if name.is_empty() {
            continue;
        }
        if let Some(rest) = strip_leading_ci(without_at, name) {
            let after_sep = rest
                .trim_start()
                .strip_prefix(':')
                .or_else(|| rest.trim_start().strip_prefix('—'))
                .or_else(|| rest.trim_start().strip_prefix('–'))
                .or_else(|| rest.trim_start().strip_prefix('-'));
            if let Some(body) = after_sep {
                let body = body.trim();
                if body.chars().count() >= 4 {
                    return body.to_string();
                }
            }
        }
    }
    trimmed.to_string()
}

fn extract_step_title(raw_item: &str, bots: &[Bot]) -> String {
    let trimmed = raw_item.trim();
    let mut candidate = String::new();

    // 1. Bold lead-in: `**Step title**: details...` or `**Step title** — details...`
    if let Some(after_open) = trimmed.strip_prefix("**") {
        if let Some(close_idx) = after_open.find("**") {
            let bold_raw = strip_markdown_inline(&after_open[..close_idx]);
            let bold_clean = strip_trailing_owner_tags(&bold_raw, bots);
            let bold_clean = bold_clean
                .trim()
                .trim_end_matches([':', '.', '-', '—', '–'])
                .trim();
            let bold_stripped = strip_generic_step_label_prefix(bold_clean);
            let rest_after_bold = after_open[close_idx + 2..]
                .trim_start()
                .trim_start_matches([':', '-', '—', '–'])
                .trim();
            let is_just_bot = bots
                .iter()
                .any(|b| b.name.trim().eq_ignore_ascii_case(bold_stripped.trim_start_matches('@')));

            if !bold_stripped.is_empty() && bold_stripped.chars().count() >= 4 && !is_just_bot {
                candidate = bold_stripped.to_string();
            } else if !rest_after_bold.is_empty() {
                candidate = strip_markdown_inline(rest_after_bold);
            }
        }
    }

    if candidate.is_empty() {
        let plain = strip_markdown_inline(trimmed);
        let no_prefix = strip_leading_owner_prefix(&plain, bots);
        let no_generic = strip_generic_step_label_prefix(&no_prefix).to_string();
        let no_tags = strip_trailing_owner_tags(&no_generic, bots);
        let mut clause = no_tags.as_str();
        for sep in [" — ", " – ", ": "] {
            if let Some(pos) = clause.find(sep) {
                let head = clause[..pos].trim();
                if head.split_whitespace().count() >= 2
                    && head.chars().count() >= 8
                    && head.chars().count() <= 85
                {
                    clause = head;
                    break;
                }
            }
        }
        if clause.chars().count() > 100 {
            if let Some(dot) = clause.find(". ") {
                let head = clause[..dot].trim();
                if head.chars().count() >= 12 {
                    clause = head;
                }
            }
        }
        candidate = clause.to_string();
    }

    let cleaned = strip_trailing_owner_tags(&candidate, bots);
    let cleaned = cleaned
        .trim()
        .trim_matches(|c: char| matches!(c, '-' | '•' | '*' | ' '))
        .trim_end_matches([':', '.', ',', ';', '-', '—', '–'])
        .trim();
    if cleaned.chars().count() > 100 {
        trim_words_to_limit(cleaned, 100, None)
    } else {
        truncate_chars(cleaned, 120)
    }
}

/// Fallback extractor that parses concrete numbered logical implementation steps from a
/// planner/implementer markdown response when no explicit ```task-updates block was emitted.
/// Ignores fenced code blocks, indented sub-bullets, and `Re-plan if:` / non-plan sections.
pub fn extract_logical_steps_from_plan(
    content: &str,
    default_owner: Option<&str>,
    bots: &[Bot],
) -> Vec<GoalTaskDraft> {
    struct PlanSection {
        is_plan: bool,
        is_excluded: bool,
        items: Vec<String>,
    }

    let mut sections: Vec<PlanSection> = vec![PlanSection {
        is_plan: false,
        is_excluded: false,
        items: Vec::new(),
    }];
    let mut heading_steps: Vec<String> = Vec::new();
    let mut in_code_fence = false;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }

        if let Some(step_heading) = parse_step_heading(raw_line) {
            if !sections.last().map(|s| s.is_excluded).unwrap_or(false)
                && !is_replan_trigger_line(step_heading)
            {
                heading_steps.push(step_heading.to_string());
            }
            continue;
        }

        if let Some(heading_norm) = parse_plan_section_heading(raw_line) {
            sections.push(PlanSection {
                is_plan: is_plan_heading(&heading_norm),
                is_excluded: is_excluded_plan_heading(&heading_norm),
                items: Vec::new(),
            });
            continue;
        }

        if let Some(item) = parse_top_level_numbered_item(raw_line) {
            if let Some(cur) = sections.last_mut() {
                if !cur.is_excluded && !is_replan_trigger_line(item) {
                    cur.items.push(item.to_string());
                }
            }
        }
    }

    let plan_section_items: Vec<String> = sections
        .iter()
        .filter(|s| s.is_plan && !s.is_excluded)
        .flat_map(|s| s.items.iter().cloned())
        .collect();

    let selected: Vec<String> = if plan_section_items.len() >= 2 {
        plan_section_items
    } else if heading_steps.len() >= 2 {
        heading_steps
    } else if let Some(sec) = sections
        .iter()
        .find(|s| !s.is_excluded && s.items.len() >= 2)
    {
        sec.items.clone()
    } else {
        return Vec::new();
    };

    let mut out: Vec<GoalTaskDraft> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw_item in selected {
        if out.len() >= MAX_WORKFLOW_TASKS {
            break;
        }
        let title = extract_step_title(&raw_item, bots);
        if title.chars().count() < 3 {
            continue;
        }
        if !seen.insert(title.to_ascii_lowercase()) {
            continue;
        }
        let owner = infer_step_owner(&raw_item, default_owner, bots);
        out.push(GoalTaskDraft {
            title,
            owner,
            status: None,
        });
    }

    if out.len() < 2 {
        Vec::new()
    } else {
        out
    }
}

fn task_owned_by_bot(task: &WorkflowTask, bot: &Bot) -> bool {
    if let Some(ref oid) = task.owner_bot_id {
        if oid == &bot.id {
            return true;
        }
    }
    if let Some(ref oname) = task.owner_bot_name {
        if oname.trim().eq_ignore_ascii_case(&bot.name) {
            return true;
        }
    }
    false
}

fn is_decision_or_spec_task(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    let is_impl_or_verify = lower.contains("implement")
        || lower.contains("build")
        || lower.contains("verify")
        || lower.contains("test")
        || lower.contains("qa");
    if is_impl_or_verify {
        return false;
    }
    lower.contains("clarify")
        || lower.contains("decision")
        || lower.contains("grill")
        || lower.contains("spec")
        || lower.contains("requirements")
}

/// Automatically advances high-level workflow task statuses as workflow stages and bot turns progress.
pub fn advance_workflow_tasks_for_turn(
    tasks: &mut [WorkflowTask],
    bot: &Bot,
    stage: &str,
    turn_status: &str,
) {
    if tasks.is_empty() {
        return;
    }

    if stage == "done" {
        for t in tasks.iter_mut() {
            if t.status != "failed" {
                t.status = "done".to_string();
            }
        }
        return;
    }

    if stage == "spec_review" || stage == "implementing" {
        for t in tasks.iter_mut() {
            if matches!(t.status.as_str(), "pending" | "in_progress" | "needs_input")
                && is_decision_or_spec_task(&t.title)
            {
                t.status = "done".to_string();
            }
        }
    }

    let owns_any = tasks.iter().any(|t| task_owned_by_bot(t, bot));

    match turn_status {
        "start" => {
            if owns_any {
                let already_in_progress = tasks
                    .iter()
                    .any(|t| t.status == "in_progress" && task_owned_by_bot(t, bot));
                if !already_in_progress {
                    if let Some(t) = tasks
                        .iter_mut()
                        .find(|t| t.status == "pending" && task_owned_by_bot(t, bot))
                    {
                        t.status = "in_progress".to_string();
                    }
                }
            } else if let Some(t) = tasks.iter_mut().find(|t| {
                t.status == "pending"
                    && t.owner_bot_id.is_none()
                    && t.owner_bot_name.is_none()
            }) {
                t.status = "in_progress".to_string();
            } else if !tasks.iter().any(|t| t.status == "in_progress") {
                if let Some(t) = tasks.iter_mut().find(|t| t.status == "pending") {
                    t.status = "in_progress".to_string();
                }
            }
        }
        "completed" | "blocked" | "failed" => {
            let next_status = match turn_status {
                "blocked" => "needs_input",
                "failed" => "failed",
                _ => "done",
            };
            if let Some(t) = tasks
                .iter_mut()
                .find(|t| t.status == "in_progress" && task_owned_by_bot(t, bot))
            {
                t.status = next_status.to_string();
            } else if !owns_any {
                if let Some(t) = tasks.iter_mut().find(|t| {
                    t.status == "in_progress"
                        && t.owner_bot_id.is_none()
                        && t.owner_bot_name.is_none()
                }) {
                    t.status = next_status.to_string();
                }
            }
        }
        _ => {}
    }
}

/// Extracts a fenced ```spec-draft ... ``` markdown block from a lead bot response.
pub fn parse_spec_draft(raw: &str) -> (String, Option<String>) {
    let Some((start, end, body)) = extract_fenced_block_ci(raw, b"```spec-draft", true) else {
        return (raw.trim().to_string(), None);
    };
    if body.trim().is_empty() {
        return (raw.trim().to_string(), None);
    }
    (remove_span(raw, start, end), Some(body.trim().to_string()))
}

/// Extracts a fenced ```implementation-outcome ... ``` block from a sub-chat bot response.
pub fn parse_implementation_outcome(raw: &str) -> (String, Option<String>) {
    let Some((start, end, body)) =
        extract_fenced_block_ci(raw, b"```implementation-outcome", true)
    else {
        return (raw.trim().to_string(), None);
    };
    let trimmed_body = body.trim();
    if trimmed_body.is_empty() {
        return (raw.trim().to_string(), None);
    }
    (remove_span(raw, start, end), Some(trimmed_body.to_string()))
}

/// Extracts a fenced ```decision-resolution ... ``` block from a decision sub-chat bot response.
pub fn parse_decision_resolution(raw: &str) -> (String, Option<String>) {
    let Some((start, end, body)) =
        extract_fenced_block_ci(raw, b"```decision-resolution", true)
    else {
        return (raw.trim().to_string(), None);
    };
    let trimmed_body = body.trim();
    if trimmed_body.is_empty() {
        return (raw.trim().to_string(), None);
    }
    (remove_span(raw, start, end), Some(trimmed_body.to_string()))
}

/// Detects when the user has selected/confirmed an outcome in a decision side chat and the bot
/// confirmed it (not still asking/waiting on the user), returning a concise resolution summary.
pub fn detect_selected_decision_outcome(user_text: &str, bot_reply: &str) -> Option<String> {
    let user_trimmed = user_text.trim();
    let bot_trimmed = bot_reply.trim();
    if user_trimmed.is_empty() || bot_trimmed.is_empty() {
        return None;
    }
    if user_trimmed.ends_with('?') {
        return None;
    }
    if looks_like_waiting_on_user(bot_trimmed) || bot_trimmed.ends_with('?') {
        return None;
    }

    let user_lower = user_trimmed.to_ascii_lowercase();
    let normalized = user_lower.trim_matches(|c: char| matches!(c, '.' | '!' | ',' | ':' | ';'));
    let exact_short = [
        "a",
        "b",
        "c",
        "d",
        "1",
        "2",
        "3",
        "4",
        "#1",
        "#2",
        "#3",
        "option a",
        "option b",
        "option c",
        "option 1",
        "option 2",
        "option 3",
        "yes",
        "yep",
        "confirmed",
        "approved",
        "agreed",
        "lgtm",
        "locked in",
        "sounds good",
    ];
    let selection_phrases = [
        "let's go with",
        "lets go with",
        "go with",
        "i'll go with",
        "ill go with",
        "i choose",
        "i pick",
        "we'll use",
        "well use",
        "let's use",
        "lets use",
        "use option",
        "pick option",
        "choose option",
        "do option",
        "option a",
        "option b",
        "option c",
        "option 1",
        "option 2",
        "option 3",
        "lock it in",
        "locked in",
        "sounds good",
        "that works",
        "agreed",
        "approved",
        "confirmed",
        "settled",
        "decided on",
        "final answer",
        "go ahead",
        "let's do",
        "lets do",
        "ship it",
    ];

    let user_selected = exact_short.contains(&normalized)
        || selection_phrases.iter().any(|p| user_lower.contains(p));
    if !user_selected {
        return None;
    }

    let cleaned = strip_code_fences(&strip_decision_sections(bot_trimmed));
    let candidate_para = cleaned
        .split("\n\n")
        .map(str::trim)
        .find(|p| !p.is_empty() && !p.starts_with('#'))
        .unwrap_or(cleaned.trim());
    let summary_raw = if !candidate_para.is_empty() && !is_trivial_status_text(candidate_para) {
        strip_markdown_inline(candidate_para)
    } else {
        let sig = extract_status_summary(&cleaned, "");
        if !sig.summary.trim().is_empty() && !is_trivial_status_text(&sig.summary) {
            sig.summary
        } else {
            user_trimmed.to_string()
        }
    };
    let collapsed: String = summary_raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return Some(user_trimmed.to_string());
    }
    let capped: String = if collapsed.chars().count() > 240 {
        let mut s: String = collapsed.chars().take(239).collect();
        s.push('…');
        s
    } else {
        collapsed
    };
    Some(capped)
}

/// Returns true when the user's sub-chat message agrees to or instructs implementation.
pub fn user_agreed_implementation(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let explicit_approvals = [
        "go ahead",
        "agreed",
        "approved",
        "let's implement",
        "lets implement",
        "please implement",
        "do it",
        "ship it",
        "build it",
        "fix it",
        "lgtm",
    ];
    let is_question = trimmed.ends_with('?');
    if is_question {
        return explicit_approvals.iter().any(|p| lower.contains(p));
    }
    let agreement_phrases = [
        "implement",
        "go ahead",
        "ship it",
        "build it",
        "make the change",
        "make those changes",
        "apply this",
        "apply it",
        "apply the fix",
        "apply the change",
        "do it",
        "let's do it",
        "lets do it",
        "let's build",
        "lets build",
        "let's ship",
        "proceed with",
        "execute this",
        "execute it",
        "fix it",
        "patch it",
        "agreed",
        "approved",
        "lgtm",
    ];
    agreement_phrases.iter().any(|p| lower.contains(p))
}

/// Returns true when raw ACP output contains a mutating or execution tool marker.
pub fn raw_output_used_implementation_tools(raw_text: &str) -> bool {
    let lower = raw_text.to_ascii_lowercase();
    let read_only_markers = [
        "read_file",
        "view_file",
        "grep_search",
        "grep",
        "list_dir",
        "find_by_name",
        "search_files",
        "web_search",
        "read ",
    ];
    let mutating_markers = [
        "edit",
        "write",
        "create",
        "patch",
        "run",
        "exec",
        "bash",
        "shell",
        "terminal",
        "replace",
        "delete",
        "apply",
        "multi_replace",
        "command",
    ];

    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find("[using tool:") {
        let start = search_from + rel + "[using tool:".len();
        let rest = &lower[start..];
        let end_rel = rest.find(']').unwrap_or_else(|| rest.len().min(200));
        let tool_desc = rest[..end_rel].trim();
        let is_read_only = read_only_markers
            .iter()
            .any(|ro| tool_desc.starts_with(ro))
            && !mutating_markers.iter().any(|m| tool_desc.contains(m));
        if !is_read_only && mutating_markers.iter().any(|m| tool_desc.contains(m)) {
            return true;
        }
        search_from = start + end_rel;
    }
    false
}

/// Returns true when a bot message appears to be waiting on user input rather than delivering
/// a completed implementation outcome.
pub fn looks_like_waiting_on_user(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let waiting_phrases = [
        "standing by",
        "to unblock",
        "please share",
        "please provide",
        "once you share",
        "once @local user",
        "once the user",
        "awaiting your",
        "waiting on you",
        "waiting for your",
        "before i can",
        "let me know which",
        "need from you",
    ];
    waiting_phrases.iter().any(|p| lower.contains(p))
}

/// Decides whether a sub-chat turn represents an agreed, completed implementation outcome
/// that should be promoted as an `outcome_card` in the main thread.
pub fn should_promote_subchat_outcome(
    user_text: &str,
    raw_bot_output: &str,
    clean_bot_output: &str,
    explicit_outcome: Option<&str>,
    had_handoff_work: bool,
    has_artifacts: bool,
    is_blocked: bool,
) -> bool {
    if is_blocked {
        return false;
    }
    if let Some(outcome_body) = explicit_outcome {
        let trimmed = outcome_body.trim();
        if !trimmed.is_empty() {
            return !looks_like_waiting_on_user(trimmed);
        }
    }
    if raw_output_used_implementation_tools(raw_bot_output)
        && !clean_bot_output.trim().is_empty()
        && !looks_like_waiting_on_user(clean_bot_output)
    {
        return true;
    }
    if user_agreed_implementation(user_text) {
        if has_artifacts {
            return true;
        }
        if looks_like_waiting_on_user(clean_bot_output) {
            return false;
        }
        let sig = extract_status_summary(clean_bot_output, "");
        return sig.status == "completed" && !is_trivial_status_text(clean_bot_output);
    }
    let _ = had_handoff_work;
    false
}

/// Strips ```goal-assessment, ```spec-draft, ```task-updates, and ```linear-action blocks so raw JSON/fences never leak.
pub fn strip_workflow_blocks(raw: &str) -> String {
    let (s1, _) = parse_goal_assessment(raw);
    let (s2, _) = parse_spec_draft(&s1);
    let (s3, _) = parse_task_updates(&s2);
    let (s4, _) = parse_linear_actions(&s3);
    s4
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum LinearAgentAction {
    Comment {
        #[serde(default)]
        issue_id: String,
        body: String,
        #[serde(default)]
        parent_id: Option<String>,
    },
    CreateIssue {
        #[serde(default)]
        team_id: String,
        title: String,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        priority: Option<i64>,
        #[serde(default)]
        project_id: Option<String>,
        #[serde(default)]
        assignee_id: Option<String>,
    },
    UpdateIssue {
        #[serde(default)]
        issue_id: String,
        #[serde(default)]
        state_name: Option<String>,
        #[serde(default)]
        state_id: Option<String>,
        #[serde(default)]
        priority: Option<i64>,
        #[serde(default)]
        assignee_id: Option<String>,
    },
    AskTeam {
        #[serde(default)]
        issue_id: String,
        question: String,
        #[serde(default)]
        mention_user_ids: Vec<String>,
    },
}

/// Parses and strips one or more fenced ```linear-action JSON blocks from an agent's reply.
/// Supports either a single JSON action object or a JSON array of action objects per block.
/// Always strips the fence span so raw JSON never leaks into visible prose.
pub fn parse_linear_actions(raw: &str) -> (String, Vec<LinearAgentAction>) {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawLinearActionPayload {
        Single(LinearAgentAction),
        List(Vec<LinearAgentAction>),
    }

    let mut current = raw.to_string();
    let mut actions: Vec<LinearAgentAction> = Vec::new();
    let mut guard = 0usize;

    while guard < 12 {
        let Some((start, end, body)) =
            extract_fenced_block_ci(&current, b"```linear-action", false)
        else {
            break;
        };
        guard += 1;
        if let Ok(parsed) = serde_json::from_str::<RawLinearActionPayload>(body) {
            match parsed {
                RawLinearActionPayload::Single(a) => actions.push(a),
                RawLinearActionPayload::List(list) => actions.extend(list),
            }
        }
        current = remove_span(&current, start, end);
    }

    (current.trim().to_string(), actions)
}

/// Builds stage-aware instructions for the Prompt -> Goal -> Grill -> Spec Review -> Implement flow.
pub fn build_workflow_prompt_context(
    thread: &Thread,
    _teams: &[Team],
    _bots: &[Bot],
    decisions: &[ThreadDecision],
) -> String {
    let stage = thread
        .workflow
        .as_ref()
        .map(|w| w.stage.as_str())
        .unwrap_or("intake");

    let mut sections: Vec<String> = Vec::new();

    match stage {
        "grilling" => {
            let mut buf = String::from("WORKFLOW STAGE: GRILLING (PRE-IMPLEMENTATION DESIGN)\n");
            if let Some(ref wf) = thread.workflow {
                buf.push_str(&format!(
                    "- Goal: {}\n- Difficulty / Risk: {} / {}\n",
                    wf.goal, wf.difficulty, wf.risk
                ));
            }
            let open: Vec<&ThreadDecision> =
                decisions.iter().filter(|d| d.status != "resolved").collect();
            let resolved: Vec<&ThreadDecision> =
                decisions.iter().filter(|d| d.status == "resolved").collect();
            if !resolved.is_empty() {
                buf.push_str("Settled decisions:\n");
                for d in &resolved {
                    buf.push_str(&format!(
                        "- {}: {}\n",
                        d.title,
                        if d.resolution.trim().is_empty() {
                            "Resolved"
                        } else {
                            d.resolution.trim()
                        }
                    ));
                }
            }
            if !open.is_empty() {
                buf.push_str("Open grill decisions awaiting user input:\n");
                for d in &open {
                    buf.push_str(&format!("- {}: {}\n", d.title, d.summary.trim()));
                }
            }
            buf.push_str(
                "\nRULES FOR GRILLING:\n\
                 - Do NOT edit files or start implementation yet.\n\
                 - Answer clarifying questions concisely so the user can settle open grill cards.\n\
                 - Tag decisions as `[Product]` (UX, scope, behavior) or `[Technical]` (architecture, storage, APIs, trade-offs). If a choice only refines a specific section of the Goal, Product, or Technical layer, tag it `[Refines Goal: <section>]`, `[Refines Product: <section>]`, or `[Refines Technical: <section>]`.\n\
                 - Once all grill decisions are settled (or when asked to draft the spec), synthesize the full implementation plan, architecture, files to change, and verification plan inside a fenced ```spec-draft block:\n\
                 ```spec-draft\n\
                 # Implementation Spec\n\
                 ...\n\
                 ```",
            );
            sections.push(buf);
        }
        "spec_review" => {
            let mut buf = String::from("WORKFLOW STAGE: SPEC REVIEW (AWAITING USER SIGN-OFF)\n");
            if let Some(ref wf) = thread.workflow {
                buf.push_str(&format!("- Goal: {}\n", wf.goal));
                if !wf.spec_markdown.trim().is_empty() {
                    buf.push_str(&format!("\nCurrent Spec:\n{}\n", wf.spec_markdown.trim()));
                }
            }
            buf.push_str(
                "\nRULES FOR SPEC REVIEW:\n\
                 - Do NOT edit code or run implementation tasks yet; wait until the user clicks Approve & Implement.\n\
                 - If the user asks for changes to the spec, update the spec and output the complete revised version inside a fenced ```spec-draft ... ``` block.",
            );
            sections.push(buf);
        }
        "implementing" | "done" => {
            if let Some(ref wf) = thread.workflow {
                let mut buf = String::from("WORKFLOW STAGE: DIRECT IMPLEMENTATION\n");
                buf.push_str(&format!("- Approved Goal: {}\n", wf.goal));
                if !wf.spec_markdown.trim().is_empty() {
                    buf.push_str(&format!("\nApproved Spec:\n{}\n", wf.spec_markdown.trim()));
                }
                let resolved: Vec<&ThreadDecision> =
                    decisions.iter().filter(|d| d.status == "resolved").collect();
                if !resolved.is_empty() {
                    buf.push_str("\nSettled Decisions:\n");
                    for d in resolved {
                        buf.push_str(&format!(
                            "- {}: {}\n",
                            d.title,
                            if d.resolution.trim().is_empty() {
                                "Resolved"
                            } else {
                                d.resolution.trim()
                            }
                        ));
                    }
                }
                if !wf.tasks.is_empty() {
                    buf.push_str("\nCurrent Goal Tasks:\n");
                    for t in &wf.tasks {
                        buf.push_str(&format!("- [{}] {}\n", t.status, t.title));
                    }
                }
                buf.push_str(
                    "\nExecute the goal directly using the Linear ticket and attached repository context, and verify all changes end-to-end:\n\
                     - Break the work into concrete, atomic `WorkflowTask`s matching the real implementation & verification units by appending a fenced ```task-updates JSON object (stripped from visible prose): `{\"replace\": true, \"tasks\": [{\"title\": \"Concrete logical step\", \"status\": \"in_progress | pending | done\"}]}`. Update task statuses as each unit starts or finishes.\n\
                     - Execute directly in one cohesive flow: inspect the codebase, edit files, run builds/tests, and verify end-to-end.\n\
                     - **Atomic Git Commits**: When working in a git repository, break changes into **very atomic commits** (one small, focused logical change per commit) so PR Guide can isolate behavior changes from mechanical/supporting edits. Keep core behavior/feature/fix/API/security edits separate from refactors, formatting/styling, tests, and docs. Use clear conventional subjects (`feat:`, `fix:`, `security:`, `perf:`, `refactor:`, `style:`, `test:`, `docs:`, `chore:`) and commit each verified logical unit cleanly (`git add <paths> && git commit -m \"...\"`). Never push to a remote unless explicitly asked.\n\
                     - When all work is verified and complete, present a concise, user-facing **Proposed Solution** summary of ONLY what functionality was added, changed, or fixed in plain language (ready to post back to Linear)—omit raw file paths, commit hashes, symbol names, diff stats, and test logs because PR Guide covers file-level technicals. Only raise a `### Open Decisions` card if genuinely blocked on a user decision.",
                );
                sections.push(buf);
            }
        }
        _ => {
            let buf = String::from(
                "WORKFLOW STAGE: AUTO-DECIDE GOAL & RISK INTAKE\n\
                 Before implementing any concrete feature, fix, or multi-step task:\n\
                 1. Gather quick context first using the Linear ticket and attached repository files (do NOT edit code yet if there is meaningful ambiguity or risk).\n\
                 2. Auto-decide how to proceed based on ambiguity, reversibility, and parallelizability:\n\
                    - **Clear, low-risk, or easily reversible work** → set `\"needs_grill\": false`, `\"grill_questions\": []`, and execute directly without nagging the user.\n\
                    - **Meaningful product ambiguity or hard-to-reverse technical choice** (schema, auth, API contract, destructive migration) → set `\"needs_grill\": true` with 2–4 crisp `grill_questions` (or use `ask_team` on Linear when a teammate owns the answer), and do NOT edit code yet.\n\
                    - **Parallelizable work (2+ genuinely independent, non-overlapping tracks across disjoint files, modules, or tickets)** → include `\"swarm_suggestion\"` with `\"recommended\": true`, a 1-sentence `\"reason\"`, and 2+ concrete `\"tracks\"`. Omit `swarm_suggestion` (or set `\"recommended\": false`) for small or sequential tasks.\n\
                    - **Explicit user overrides**: always respect `/grill` (force `needs_grill: true` with crisp questions) or `/swarm` (proceed directly with parallel execution tracks) when the user explicitly includes them in the prompt.\n\
                 3. Append ONE fenced JSON block tagged `goal-assessment`:\n\
                 ```goal-assessment\n\
                 {\n  \
                   \"thread_title\": \"2-5 word crisp title\",\n  \
                   \"goal\": \"Concise 1-sentence objective\",\n  \
                   \"context_summary\": \"Key context gathered so far\",\n  \
                   \"difficulty\": \"simple | moderate | complex\",\n  \
                   \"risk\": \"low | medium | high\",\n  \
                   \"needs_grill\": false,\n  \
                   \"rationale\": \"Why this difficulty/risk assessment fits\",\n  \
                   \"tasks\": [\n    \
                     {\"title\": \"Concrete logical step\"}\n  \
                   ],\n  \
                   \"grill_questions\": [\n    \
                     {\"title\": \"Product or hard-to-reverse choice\", \"summary\": \"Options & trade-offs to decide before coding\", \"category\": \"product | technical\"}\n  \
                   ],\n  \
                   \"swarm_suggestion\": {\n    \
                     \"recommended\": false,\n    \
                     \"reason\": \"1-sentence why parallelizing helps (only when recommended is true)\",\n    \
                     \"tracks\": [\n      \
                       {\"title\": \"Track name\", \"scope\": \"optional dir/files\", \"model_tier\": \"neon | hydrogen\"}\n    \
                     ]\n  \
                   }\n\
                 }\n\
                 ```\n\
                 - Include as many or as few concise outcome-level `tasks` as the goal naturally requires (1–2 for a tiny tweak, more for multi-part work) in execution order.\n\
                 - Tag each `grill_questions` item with `\"category\": \"product\"` (user-facing behavior, scope, UX) or `\"category\": \"technical\"` (architecture, APIs, persistence, performance). If a question refines only a specific section of an earlier layer, also include `\"refines_layer\": \"goal\" | \"product\" | \"technical\"`, `\"refines_section\": \"Short section name\"`, and `\"proposed_change\": \"Concise delta\"`.\n\
                 - Only omit `goal-assessment` for casual chat or simple standalone Q&A.\n",
            );
            sections.push(buf);
        }
    }

    sections.join("\n\n")
}

pub fn build_linear_ticket_kickoff_prompt(
    detail: &crate::linear::LinearIssueDetail,
    mode: &str,
    model_tier: &str,
    extra_instructions: Option<&str>,
) -> String {
    let issue = &detail.issue;
    let mut out = String::new();
    out.push_str(&format!(
        "Linear Ticket: **{} — {}**\n",
        issue.identifier, issue.title
    ));
    if !issue.url.trim().is_empty() {
        out.push_str(&format!("URL: {}\n", issue.url.trim()));
    }
    let mut meta: Vec<String> = Vec::new();
    if let Some(ref st) = issue.state {
        meta.push(format!("Status: {}", st.name));
    }
    if !issue.priority_label.trim().is_empty() {
        meta.push(format!("Priority: {}", issue.priority_label));
    }
    if let Some(ref proj) = issue.project_name {
        meta.push(format!("Project: {proj}"));
    }
    if !issue.labels.is_empty() {
        let lbls: Vec<&str> = issue.labels.iter().map(|l| l.name.as_str()).collect();
        meta.push(format!("Labels: {}", lbls.join(", ")));
    }
    if !meta.is_empty() {
        out.push_str(&format!("{}\n", meta.join(" · ")));
    }

    if !issue.description.trim().is_empty() {
        out.push_str("\n### Ticket Specification\n");
        out.push_str(issue.description.trim());
        out.push('\n');
    }

    if !detail.comments.is_empty() {
        out.push_str("\n### Recent Linear Comments\n");
        for c in detail.comments.iter().rev().take(6).rev() {
            let body = c.body.trim();
            if !body.is_empty() {
                out.push_str(&format!("- **{}**: {}\n", c.user_name, body));
            }
        }
    }

    if let Some(extra) = extra_instructions.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!("\n### Additional Instructions\n{extra}\n"));
    }

    if mode.eq_ignore_ascii_case("grill") {
        out.push_str(
            "\n### Action\nAnalyze this Linear ticket against the repository, identify any ambiguous product or technical choices, and produce a `goal-assessment` with crisp grill questions before editing code.",
        );
    } else {
        let tier_label = if model_tier.eq_ignore_ascii_case("hydrogen") {
            "Hydrogen (easy/fast)"
        } else {
            "Neon (coding)"
        };
        out.push_str(&format!(
            "\n### Action\nStart autonomous swarm execution ({tier_label}) for **{}**. Break the work into concrete logical tasks (`task-updates`), implement and verify every change with atomic commits in this worktree, and conclude with a concise Proposed Solution summary ready to post back to Linear.",
            issue.identifier
        ));
    }

    out
}

pub fn format_referenced_ticket_context(detail: &crate::linear::LinearIssueDetail) -> String {
    let issue = &detail.issue;
    let mut out = format!(
        "### Referenced Linear Ticket ({})\n**{}**\n",
        issue.identifier, issue.title
    );
    let mut meta: Vec<String> = Vec::new();
    if let Some(ref st) = issue.state {
        meta.push(format!("Status: {}", st.name));
    }
    if !issue.priority_label.trim().is_empty() {
        meta.push(format!("Priority: {}", issue.priority_label));
    }
    if let Some(ref assignee) = issue.assignee_name {
        meta.push(format!("Assignee: {assignee}"));
    }
    if let Some(ref proj) = issue.project_name {
        meta.push(format!("Project: {proj}"));
    }
    if !issue.labels.is_empty() {
        let lbls: Vec<&str> = issue.labels.iter().map(|l| l.name.as_str()).collect();
        meta.push(format!("Labels: {}", lbls.join(", ")));
    }
    meta.push(format!("Issue ID: `{}`", issue.id));
    if !issue.url.trim().is_empty() {
        meta.push(format!("URL: {}", issue.url.trim()));
    }
    out.push_str(&format!("{}\n", meta.join(" · ")));

    if !issue.description.trim().is_empty() {
        out.push_str("\nDescription:\n");
        out.push_str(&truncate_chars(&issue.description, 2000));
        out.push('\n');
    }

    if !detail.comments.is_empty() {
        out.push_str("\nRecent comments:\n");
        for c in detail.comments.iter().rev().take(6).rev() {
            let body = c.body.trim();
            if !body.is_empty() {
                out.push_str(&format!(
                    "- **{}**: {}\n",
                    c.user_name,
                    truncate_chars(body, 320)
                ));
            }
        }
    }

    out.trim_end().to_string()
}

pub fn format_referenced_chat_context(
    thread: &Thread,
    decisions: &[ThreadDecision],
    messages: &[ThreadMessage],
) -> String {
    const MAX_TOTAL_CHARS: usize = 3000;
    let mut out = format!("### Referenced Chat (#{} — {})\n", thread.slug, thread.title);

    if let Some(ref wf) = thread.workflow {
        if !wf.goal.trim().is_empty() {
            out.push_str(&format!("Goal: {}\n", truncate_chars(&wf.goal, 280)));
        }
        if !wf.spec_markdown.trim().is_empty() {
            out.push_str(&format!(
                "Spec summary:\n{}\n",
                truncate_chars(&wf.spec_markdown, 650)
            ));
        }
    } else if !thread.topic.trim().is_empty() {
        out.push_str(&format!("Topic: {}\n", truncate_chars(&thread.topic, 280)));
    }

    let settled: Vec<&ThreadDecision> = decisions
        .iter()
        .filter(|d| d.status == "resolved")
        .take(6)
        .collect();
    if !settled.is_empty() {
        out.push_str("Settled decisions:\n");
        for d in settled {
            let res = if d.resolution.trim().is_empty() {
                "Resolved".to_string()
            } else {
                truncate_chars(&d.resolution, 200)
            };
            out.push_str(&format!("- {}: {}\n", truncate_chars(&d.title, 120), res));
        }
    }

    let non_system: Vec<&ThreadMessage> = messages
        .iter()
        .filter(|m| m.sender_type != "system" && !m.content.trim().is_empty())
        .collect();
    let recent: Vec<&ThreadMessage> = non_system
        .iter()
        .rev()
        .take(8)
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();

    if !recent.is_empty() {
        out.push_str("Recent messages:\n");
        for m in recent {
            let cleaned = strip_workflow_blocks(&m.content);
            let trimmed = cleaned.trim();
            if trimmed.is_empty() {
                continue;
            }
            let line = format!("- **{}**: {}\n", m.sender_name, truncate_chars(trimmed, 360));
            if out.chars().count() + line.chars().count() > MAX_TOTAL_CHARS {
                let remaining = MAX_TOTAL_CHARS.saturating_sub(out.chars().count());
                if remaining > 24 {
                    out.push_str(&truncate_chars(&line, remaining));
                    out.push('\n');
                }
                break;
            }
            out.push_str(&line);
        }
    }

    truncate_chars(&out, MAX_TOTAL_CHARS)
}

pub fn format_referenced_person_context(cref: &ContextRef) -> String {
    let mut out = format!("### Referenced Teammate (@{})\n", cref.label.trim());
    if let Some(ref sub) = cref.subtitle {
        if !sub.trim().is_empty() {
            out.push_str(&format!("Details: {}\n", sub.trim()));
        }
    }
    if let Some(ref url) = cref.url {
        if !url.trim().is_empty() {
            out.push_str(&format!(
                "Linear profile URL (use this exact bare URL to natively @mention them in Linear comments): {}\n",
                url.trim()
            ));
        }
    }
    out.trim_end().to_string()
}

fn text_mentions_linear_or_ticket(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("linear") || lower.contains("ticket") {
        return true;
    }
    for token in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        let cleaned = token.trim_matches('-');
        if crate::linear::looks_like_linear_identifier(cleaned) {
            return true;
        }
    }
    false
}

pub fn should_inject_linear_actions(thread: &Thread, history: &[ThreadMessage]) -> bool {
    if thread.linear_issue_id.is_some() {
        return true;
    }
    for msg in history.iter().rev().filter(|m| m.sender_type == "user").take(5) {
        if let Some(refs) = msg
            .metadata
            .as_ref()
            .and_then(|m| m.get("context_refs"))
            .and_then(|v| v.as_array())
        {
            for r in refs {
                let kind = r.get("kind").and_then(|k| k.as_str()).unwrap_or("");
                if kind == "ticket" || kind == "person" {
                    return true;
                }
            }
        }
        if text_mentions_linear_or_ticket(&msg.content) {
            return true;
        }
    }
    false
}

pub fn build_linear_headless_actions_prompt(
    thread: &Thread,
    workspace: Option<&crate::linear::LinearWorkspaceSnapshot>,
) -> String {
    let mut lines: Vec<String> = vec![
        "LINEAR HEADLESS ACTIONS:".to_string(),
        "Linear is connected headlessly. When the user asks you to comment on, create, or update a Linear ticket, emit a fenced ```linear-action JSON block in your reply (the runtime executes it automatically and hides the raw JSON from chat).".to_string(),
        "Supported schemas (emit one object or a JSON array of objects):".to_string(),
        r#"- Comment: {"action": "comment", "issue_id": "<issue-uuid-or-id>", "body": "markdown text (use bare Linear profile URLs for @mentions)", "parent_id": null}"#.to_string(),
        r#"- Create issue: {"action": "create_issue", "team_id": "<team-uuid>", "title": "...", "description": "...", "priority": 3, "project_id": null, "assignee_id": null}"#.to_string(),
        r#"- Update issue: {"action": "update_issue", "issue_id": "<issue-uuid-or-id>", "state_name": "In Progress | In Review | Done", "priority": null, "assignee_id": null}"#.to_string(),
        r#"- Ask team (posts a question to Linear and awaits their reply to auto-resume this chat): {"action": "ask_team", "issue_id": "<issue-uuid-or-id>", "question": "concise question for the team", "mention_user_ids": ["<user-uuid>"]}"#.to_string(),
    ];

    if let Some(ref lid) = thread.linear_issue_id {
        let ident = thread
            .linear_issue_identifier
            .as_deref()
            .unwrap_or("linked issue");
        lines.push(format!("Currently linked issue for this chat: {ident} (issue_id: `{lid}`)."));
    }

    if let Some(ws) = workspace {
        if !ws.teams.is_empty() {
            let mut team_parts: Vec<String> = Vec::new();
            for t in ws.teams.iter().take(8) {
                let state_names: Vec<&str> = t.states.iter().map(|s| s.name.as_str()).collect();
                team_parts.push(format!(
                    "- {} (`{}`): states [{}]",
                    t.key,
                    t.id,
                    state_names.join(", ")
                ));
            }
            lines.push(format!("Available Linear teams:\n{}", team_parts.join("\n")));
        }
        if !ws.users.is_empty() {
            let people: Vec<String> = ws
                .users
                .iter()
                .take(15)
                .map(|u| match u.url.as_deref() {
                    Some(url) => format!("{} (`{}`, mention URL: {})", u.display_name, u.id, url),
                    None => format!("{} (`{}`)", u.display_name, u.id),
                })
                .collect();
            lines.push(format!("Linear teammates: {}", people.join("; ")));
        }
    }

    lines.join("\n")
}

/// Builds a `SIDE THREAD CONTEXT` system prompt section so bots inside a side thread
/// have full visibility into the parent thread's goal and any anchored parent message/spec.
pub fn build_side_thread_context(
    parent_thread: &Thread,
    anchored_message: Option<&ThreadMessage>,
) -> String {
    let mut sections = Vec::new();
    let topic = if parent_thread.topic.trim().is_empty() {
        "General collaboration"
    } else {
        parent_thread.topic.trim()
    };

    sections.push(format!(
        "SIDE THREAD CONTEXT:\n\
         You are in a focused side thread branched off the main thread \"{}\" (slug: #{}).\n\
         Main thread goal/topic: {}\n\
         Help explore details, resolve open questions, and drive concrete decisions that can be posted back to the main thread.",
        parent_thread.title, parent_thread.slug, topic
    ));

    if let Some(msg) = anchored_message {
        let sender = if msg.sender_name.trim().is_empty() {
            "Participant"
        } else {
            msg.sender_name.trim()
        };
        sections.push(format!(
            "Anchored message from main thread (by {}):\n\"\"\"\n{}\n\"\"\"",
            sender,
            msg.content.trim()
        ));
    }

    sections.join("\n\n")
}

/// Builds a `DECISION SUB-CHAT CONTEXT` system prompt section so bots inside a
/// decision sub-chat stay focused solely on helping resolve that specific decision.
pub fn build_decision_sub_chat_context(
    decision: &ThreadDecision,
    parent_thread: &Thread,
    anchored_message: Option<&ThreadMessage>,
) -> String {
    let mut sections = Vec::new();
    let topic = if parent_thread.topic.trim().is_empty() {
        "General collaboration"
    } else {
        parent_thread.topic.trim()
    };

    let mut header = format!(
        "DECISION SUB-CHAT CONTEXT:\n\
         You are in a dedicated decision sub-chat for the main thread \"{}\" (slug: #{}).\n\
         Main thread goal/topic: {}\n\
         Decision to resolve: \"{}\"\n\
         Current status: {}",
        parent_thread.title, parent_thread.slug, topic, decision.title, decision.status
    );
    if !decision.summary.trim().is_empty() {
        header.push_str(&format!("\nDecision context: {}", decision.summary.trim()));
    }
    if !decision.resolution.trim().is_empty() {
        header.push_str(&format!(
            "\nCurrent resolution: {}",
            decision.resolution.trim()
        ));
    }
    header.push_str(
        "\nFocus solely on helping the user weigh trade-offs and reach a clear, concrete decision on this specific question. Keep responses crisp and actionable.",
    );
    sections.push(header);

    if let Some(msg) = anchored_message {
        let sender = if msg.sender_name.trim().is_empty() {
            "Participant"
        } else {
            msg.sender_name.trim()
        };
        sections.push(format!(
            "Originating message from main thread (by {}):\n\"\"\"\n{}\n\"\"\"",
            sender,
            msg.content.trim()
        ));
    }

    sections.join("\n\n")
}

fn strip_markdown_inline(input: &str) -> String {
    let mut s = input.to_string();
    // Convert markdown links [label](url) -> label
    while let Some(open_b) = s.find('[') {
        if let Some(close_b_rel) = s[open_b + 1..].find("](") {
            let close_b = open_b + 1 + close_b_rel;
            if let Some(close_p_rel) = s[close_b + 2..].find(')') {
                let close_p = close_b + 2 + close_p_rel;
                let label = s[open_b + 1..close_b].to_string();
                s.replace_range(open_b..=close_p, &label);
                continue;
            }
        }
        break;
    }
    let cleaned: String = s
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '~' | '#'))
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_bullet_prefix(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    // Checkbox bullets: - [ ] or - [x] or * [ ]
    for prefix in [
        "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] ", "- ", "* ", "• ", "+ ",
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return Some(rest.trim());
        }
    }
    // Numbered list: 1. item or 1) item
    let digit_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 && digit_len <= 3 {
        let after_digits = &trimmed[digit_len..];
        if let Some(rest) = after_digits
            .strip_prefix(". ")
            .or_else(|| after_digits.strip_prefix(") "))
        {
            return Some(rest.trim());
        }
    }
    None
}

fn split_title_and_summary(raw_item: &str) -> (String, String) {
    let item = raw_item.trim();
    // 1. Bold-prefixed: **Title**: summary / **Title:** summary / **Title** — summary
    if let Some(after_open) = item.strip_prefix("**") {
        if let Some(close_idx) = after_open.find("**") {
            let bold_part = &after_open[..close_idx];
            let rest = after_open[close_idx + 2..].trim_start();
            let title_clean = bold_part
                .trim()
                .trim_end_matches(|c: char| matches!(c, ':' | '—' | '–' | '-'))
                .trim();
            let summary_clean = rest
                .trim_start_matches(|c: char| matches!(c, ':' | '—' | '–' | '-' | ' '))
                .trim();
            if !title_clean.is_empty() {
                return (
                    strip_markdown_inline(title_clean),
                    strip_markdown_inline(summary_clean),
                );
            }
        }
    }

    // 2. Dash/em-dash separators: " — ", " – ", " - "
    for sep in [" — ", " – ", " - "] {
        if let Some(idx) = item.find(sep) {
            let left = item[..idx].trim();
            let right = item[idx + sep.len()..].trim();
            if !left.is_empty() && left.chars().count() <= 120 {
                return (strip_markdown_inline(left), strip_markdown_inline(right));
            }
        }
    }

    // 3. Colon separator: "Title: summary" (avoid splitting URLs like https://)
    if let Some(idx) = item.find(": ") {
        let left = item[..idx].trim();
        let right = item[idx + 2..].trim();
        let lower_left = left.to_lowercase();
        if !left.is_empty()
            && left.chars().count() <= 120
            && !lower_left.ends_with("http")
            && !lower_left.ends_with("https")
        {
            return (strip_markdown_inline(left), strip_markdown_inline(right));
        }
    }

    (strip_markdown_inline(item), String::new())
}

fn is_decision_section_heading(line: &str) -> Option<bool> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Markdown heading (# .. ######)
    let is_md_heading = trimmed.starts_with('#')
        && trimmed
            .trim_start_matches('#')
            .starts_with(|c: char| c.is_whitespace());
    // Standalone bold heading line like **Open Decisions** or **Open Decisions:**
    let is_bold_heading = trimmed.starts_with("**")
        && trimmed.ends_with("**")
        && trimmed.len() > 4
        && !trimmed[2..trimmed.len() - 2].contains("**");

    if !is_md_heading && !is_bold_heading {
        return None;
    }

    let heading_text = strip_markdown_inline(trimmed)
        .trim_end_matches(|c: char| matches!(c, ':' | '.' | '!' | '?'))
        .trim()
        .to_lowercase();

    let matches_target = matches!(
        heading_text.as_str(),
        "decisions"
            | "open decisions"
            | "decisions needed"
            | "open questions"
            | "key decisions"
            | "needs input"
            | "needs your input"
            | "input needed"
            | "decisions for you"
            | "user decisions"
            | "questions for you"
    ) || heading_text.starts_with("open decisions ")
        || heading_text.starts_with("decisions needed ")
        || heading_text.starts_with("open questions ")
        || heading_text.starts_with("key decisions ")
        || heading_text.starts_with("needs input ")
        || heading_text.starts_with("needs your input ")
        || heading_text.starts_with("questions for you ");

    Some(matches_target)
}

fn extract_explicit_decision_rest<'a>(candidate_body: &'a str) -> Option<&'a str> {
    let cleaned_prefix = candidate_body.trim_start_matches('*').trim_start();
    for kw in [
        "needs your input",
        "question for user",
        "decision needed",
        "needs input",
        "decision",
    ] {
        if let Some(len) = match_prefix_ci(cleaned_prefix, kw) {
            let after_word = cleaned_prefix[len..].trim_start_matches('*').trim_start();
            if let Some(rest) = after_word.strip_prefix(':') {
                let trimmed = rest.trim_start_matches('*').trim();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }
    }
    None
}

fn parse_title_layer_tags(raw_title: &str) -> (String, Option<String>, Option<String>, Option<String>) {
    let mut rest = raw_title.trim();
    let mut category: Option<String> = None;
    let mut refines_layer: Option<String> = None;
    let mut refines_section: Option<String> = None;

    while rest.starts_with('[') {
        let Some(end_bracket) = rest.find(']') else {
            break;
        };
        let tag = rest[1..end_bracket].trim();
        let lower = tag.to_ascii_lowercase();
        let mut matched = false;

        if lower == "product" {
            category = Some("product".to_string());
            matched = true;
        } else if lower == "technical" || lower == "tech" {
            category = Some("technical".to_string());
            matched = true;
        } else if let Some(after_refines) = lower.strip_prefix("refines ") {
            let orig_after = tag[8..].trim();
            if let Some((layer_raw, sec_raw)) = orig_after.split_once(':') {
                if let Some(layer) = normalize_refines_layer(Some(layer_raw)) {
                    if layer == "technical" {
                        category = Some("technical".to_string());
                    } else if layer == "product" && category.is_none() {
                        category = Some("product".to_string());
                    }
                    refines_layer = Some(layer);
                    let sec = sec_raw.trim().to_string();
                    if !sec.is_empty() {
                        refines_section = Some(sec);
                    }
                    matched = true;
                }
            } else if let Some(layer) = normalize_refines_layer(Some(after_refines)) {
                if layer == "technical" {
                    category = Some("technical".to_string());
                } else if layer == "product" && category.is_none() {
                    category = Some("product".to_string());
                }
                refines_layer = Some(layer);
                matched = true;
            }
        }

        if !matched {
            break;
        }
        rest = rest[end_bracket + 1..].trim_start();
    }

    (rest.to_string(), category, refines_layer, refines_section)
}

fn push_extracted_decision(
    out: &mut Vec<ExtractedDecision>,
    seen: &mut HashSet<String>,
    raw_title: &str,
    raw_summary: &str,
    explicit_category: Option<&str>,
    explicit_refines_layer: Option<&str>,
    explicit_refines_section: Option<&str>,
    explicit_proposed_change: Option<&str>,
) {
    if out.len() >= 10 {
        return;
    }
    let (untagged_title, tag_cat, tag_layer, tag_sec) = parse_title_layer_tags(raw_title);
    let cleaned_title = strip_markdown_inline(&untagged_title)
        .trim_matches(|c: char| matches!(c, ':' | '-' | '—' | '–' | '•' | ' '))
        .to_string();
    if cleaned_title.chars().count() < 3 {
        return;
    }
    let title: String = if cleaned_title.chars().count() > 140 {
        cleaned_title.chars().take(139).collect::<String>() + "…"
    } else {
        cleaned_title
    };
    let norm = title.to_lowercase();
    if !seen.insert(norm) {
        return;
    }
    let cleaned_summary = strip_markdown_inline(raw_summary);
    let summary: String = if cleaned_summary.chars().count() > 400 {
        cleaned_summary.chars().take(399).collect::<String>() + "…"
    } else {
        cleaned_summary
    };
    let category = normalize_decision_category(explicit_category).or(tag_cat);
    let refines_layer = normalize_refines_layer(explicit_refines_layer).or(tag_layer);
    let refines_section = explicit_refines_section
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(tag_sec);
    let proposed_change = explicit_proposed_change
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    out.push(ExtractedDecision {
        title,
        summary,
        category,
        refines_layer,
        refines_section,
        proposed_change,
    });
}

/// Extracts structured decisions from markdown content:
/// 1. Fenced ```decisions JSON arrays (`[{"title": "...", "summary": "..."}]`)
/// 2. Markdown sections headed `Decisions` / `Open Decisions` / `Decisions Needed` / `Open Questions` / `Key Decisions`
/// 3. Explicit `- Decision: ...` / `- **Decision:** ...` lines
/// Strips markdown syntax from titles, caps at 10, dedupes case-insensitively.
pub fn extract_decisions_from_markdown(content: &str) -> Vec<ExtractedDecision> {
    let mut out: Vec<ExtractedDecision> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // 1. Fenced ```decisions JSON arrays
    let needle = b"```decisions";
    let mut cursor = 0usize;
    while cursor < content.len() {
        let Some(rel_idx) = find_ascii_ci(&content[cursor..], needle) else {
            break;
        };
        let fence_start = cursor + rel_idx;
        let after_tag = &content[fence_start + needle.len()..];
        let valid_tag_boundary = after_tag
            .chars()
            .next()
            .map(|c| c == '\n' || c == '\r' || c == ' ' || c == '\t')
            .unwrap_or(false);
        if !valid_tag_boundary {
            cursor = fence_start + needle.len();
            continue;
        }
        let Some(nl) = after_tag.find('\n') else {
            break;
        };
        let json_region = &after_tag[nl + 1..];
        let Some(close_idx) = json_region.find("```") else {
            break;
        };
        let json_str = json_region[..close_idx].trim();
        if let Ok(items) = serde_json::from_str::<Vec<ExtractedDecision>>(json_str) {
            for item in items {
                push_extracted_decision(
                    &mut out,
                    &mut seen,
                    &item.title,
                    &item.summary,
                    item.category.as_deref(),
                    item.refines_layer.as_deref(),
                    item.refines_section.as_deref(),
                    item.proposed_change.as_deref(),
                );
            }
        }
        cursor = fence_start + needle.len() + nl + 1 + close_idx + 3;
        if out.len() >= 10 {
            return out;
        }
    }

    // 2. Markdown sections & 3. Explicit "- Decision: ..." lines (outside code fences)
    let mut in_code_fence = false;
    let mut in_decisions_section = false;

    for line in content.lines() {
        if out.len() >= 10 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            in_decisions_section = false;
            continue;
        }

        if let Some(matches_heading) = is_decision_section_heading(trimmed) {
            in_decisions_section = matches_heading;
            continue;
        }

        // Check explicit "- Decision: ..." / "- Decision needed: ..." / "- Needs input: ..." lines
        let candidate_body = strip_bullet_prefix(trimmed).unwrap_or(trimmed);
        if let Some(rest) = extract_explicit_decision_rest(candidate_body) {
            let (title, summary) = split_title_and_summary(rest);
            push_extracted_decision(&mut out, &mut seen, &title, &summary, None, None, None, None);
            continue;
        }

        if in_decisions_section {
            if let Some(item_body) = strip_bullet_prefix(trimmed) {
                if !item_body.is_empty() {
                    let (title, summary) = split_title_and_summary(item_body);
                    push_extracted_decision(
                        &mut out,
                        &mut seen,
                        &title,
                        &summary,
                        None,
                        None,
                        None,
                        None,
                    );
                }
            }
        }
    }

    out
}

/// Removes fenced ```decisions blocks, decision-section headings & their items,
/// and explicit `- Decision:` / `Decision needed:` lines so status summaries never
/// repeat decision items verbatim.
pub fn strip_decision_sections(content: &str) -> String {
    // 1. Remove fenced ```decisions ... ``` blocks (UTF-8 safe)
    let mut without_blocks = String::with_capacity(content.len());
    let needle = b"```decisions";
    let mut cursor = 0usize;
    while cursor < content.len() {
        let Some(rel_idx) = find_ascii_ci(&content[cursor..], needle) else {
            without_blocks.push_str(&content[cursor..]);
            break;
        };
        let fence_start = cursor + rel_idx;
        let after_tag = &content[fence_start + needle.len()..];
        let valid_tag_boundary = after_tag
            .chars()
            .next()
            .map(|c| c == '\n' || c == '\r' || c == ' ' || c == '\t')
            .unwrap_or(false);
        if !valid_tag_boundary {
            without_blocks.push_str(&content[cursor..fence_start + needle.len()]);
            cursor = fence_start + needle.len();
            continue;
        }
        without_blocks.push_str(&content[cursor..fence_start]);
        let Some(nl) = after_tag.find('\n') else {
            break;
        };
        let json_region = &after_tag[nl + 1..];
        let Some(close_idx) = json_region.find("```") else {
            break;
        };
        cursor = fence_start + needle.len() + nl + 1 + close_idx + 3;
    }

    // 2. Remove decision sections and explicit decision lines outside code fences
    let mut kept_lines: Vec<&str> = Vec::new();
    let mut in_code_fence = false;
    let mut in_decisions_section = false;

    for line in without_blocks.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            if !in_decisions_section {
                kept_lines.push(line);
            }
            continue;
        }
        if in_code_fence {
            if !in_decisions_section {
                kept_lines.push(line);
            }
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            if in_decisions_section {
                in_decisions_section = false;
                continue;
            }
            kept_lines.push(line);
            continue;
        }
        if let Some(matches_heading) = is_decision_section_heading(trimmed) {
            in_decisions_section = matches_heading;
            if !matches_heading {
                kept_lines.push(line);
            }
            continue;
        }
        if in_decisions_section {
            continue;
        }
        let candidate_body = strip_bullet_prefix(trimmed).unwrap_or(trimmed);
        if extract_explicit_decision_rest(candidate_body).is_some() {
            continue;
        }
        kept_lines.push(line);
    }

    kept_lines.join("\n").trim().to_string()
}

fn strip_leading_mentions_and_status_prefix(text: &str) -> String {
    let mut s = text.trim();
    // Strip leading `@mention` tokens (e.g. "@Builder, " or "@tech-lead: ")
    loop {
        if let Some(rest) = s.strip_prefix('@') {
            let mut end = 0usize;
            for (idx, ch) in rest.char_indices() {
                if ch.is_alphanumeric() || ch == '-' || ch == '_' {
                    end = idx + ch.len_utf8();
                } else {
                    break;
                }
            }
            if end > 0 {
                let after = rest[end..]
                    .trim_start_matches(|c: char| matches!(c, ':' | ',' | '—' | '–' | '-' | ' '));
                if after.len() < s.len() && !after.is_empty() {
                    s = after;
                    continue;
                }
            }
        }
        break;
    }

    // Strip leading explicit status label like "Status: " or "Update: "
    for prefix in [
        "status update",
        "progress",
        "completed",
        "blocked",
        "status",
        "update",
        "failed",
        "ready",
        "done",
    ] {
        if let Some(len) = match_prefix_ci(s, prefix) {
            let after = s[len..].trim_start();
            if let Some(rest) = after.strip_prefix(':') {
                let cleaned = rest.trim();
                if !cleaned.is_empty() {
                    return cleaned.to_string();
                }
            }
        }
    }

    s.to_string()
}

fn contains_any_keyword(lower: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|kw| lower.contains(kw))
}

const MAX_MULTILINE_TOOL_MARKER_BYTES: usize = 1024;
const MAX_MULTILINE_TOOL_MARKER_LINES: usize = 10;

fn find_next_acp_marker(haystack: &str) -> Option<usize> {
    let mut next_idx: Option<usize> = None;
    for needle in [
        b"__[thinking".as_slice(),
        b"_[thinking".as_slice(),
        b"__[using tool:".as_slice(),
        b"_[using tool:".as_slice(),
    ] {
        if let Some(i) = find_ascii_ci(haystack, needle) {
            next_idx = Some(match next_idx {
                Some(cur) => cur.min(i),
                None => i,
            });
        }
    }
    next_idx
}

fn find_multiline_tool_close(after: &str, is_double: bool) -> Option<usize> {
    let mut limit = after.len().min(MAX_MULTILINE_TOOL_MARKER_BYTES);
    while limit > 0 && !after.is_char_boundary(limit) {
        limit -= 1;
    }
    if let Some((nl_idx, _)) = after[..limit]
        .match_indices('\n')
        .nth(MAX_MULTILINE_TOOL_MARKER_LINES)
    {
        limit = limit.min(nl_idx);
    }
    if let Some(blank) = after[..limit].find("\n\n") {
        limit = limit.min(blank);
    }
    if let Some(blank) = after[..limit].find("\r\n\r\n") {
        limit = limit.min(blank);
    }
    if let Some(fence) = after[..limit].find("\n```") {
        limit = limit.min(fence);
    }
    let search_from = if is_double { 3 } else { 2 };
    if limit > search_from {
        if let Some(next_marker) = find_next_acp_marker(&after[search_from..limit]) {
            limit = limit.min(search_from + next_marker);
        }
    }

    let window = &after[..limit];
    let try_delim = |delim: &str, consume_extra_underscore: bool| -> Option<usize> {
        let close_rel = window.find(delim)?;
        let mut end = close_rel + delim.len();
        if consume_extra_underscore && after[end..].starts_with('_') {
            end += 1;
        }
        let line_tail = after[end..].split('\n').next().unwrap_or("");
        if !line_tail.trim().is_empty() {
            return None;
        }
        let line_start = after[..close_rel].rfind('\n').map_or(0, |n| n + 1);
        if after[line_start..close_rel].contains("_[") {
            return None;
        }
        Some(end)
    };

    if is_double {
        try_delim("]__", false).or_else(|| try_delim("]_", true))
    } else {
        try_delim("]_", false)
    }
}

/// Removes injected Antigravity ACP activity markers (`_[Thinking...]_`, `__[Thinking...]__`,
/// `_[Using tool: ...]_`, `[Thinking...]`, or truncated prefixes from older summaries)
/// from agent output so summaries, cards, and persisted chatter stay clean.
pub fn strip_acp_activity_markers(raw: &str) -> String {
    use std::borrow::Cow;
    let pass1: Cow<'_, str> = if !raw.contains('[') {
        Cow::Borrowed(raw)
    } else {
        let mut buf = String::with_capacity(raw.len());
        let mut rest = raw;
        while !rest.is_empty() {
            let Some(idx) = find_next_acp_marker(rest) else {
                buf.push_str(rest);
                break;
            };
            buf.push_str(&rest[..idx]);
            let after = &rest[idx..];
            let is_double = after.starts_with("__[");
            let is_using_tool = {
                let prefix_len = if is_double { 14 } else { 13 };
                after.len() >= prefix_len
                    && after.is_char_boundary(prefix_len)
                    && after[..prefix_len].eq_ignore_ascii_case(if is_double {
                        "__[using tool:"
                    } else {
                        "_[using tool:"
                    })
            };
            let nl_rel = after.find('\n');

            // 1. Prefer same-line closing delimiter (`]__` / `]_`).
            if is_double {
                if let Some(close_rel) = after.find("]__") {
                    if nl_rel.is_none_or(|nl| close_rel < nl) {
                        rest = &after[close_rel + 3..];
                        continue;
                    }
                }
            }
            if let Some(close_rel) = after.find("]_") {
                if nl_rel.is_none_or(|nl| close_rel < nl) {
                    let tail = &after[close_rel + 2..];
                    rest = if is_double {
                        tail.strip_prefix('_').unwrap_or(tail)
                    } else {
                        tail
                    };
                    continue;
                }
            }

            // 2. Bounded multiline close only for `Using tool:` markers (never `Thinking`).
            if is_using_tool {
                if let Some(end) = find_multiline_tool_close(after, is_double) {
                    rest = &after[end..];
                    continue;
                }
            }

            // 3. Same-line bare `]` fallback (e.g. `_[Thinking…]`).
            if let Some(close_rel) = after.find(']') {
                if nl_rel.is_none_or(|nl| close_rel < nl) {
                    let tail = &after[close_rel + 1..];
                    rest = tail
                        .strip_prefix("__")
                        .or_else(|| tail.strip_prefix('_'))
                        .unwrap_or(tail);
                    continue;
                }
            }
            // 4. Truncated/unclosed marker: drop only through end of current line.
            if let Some(nl_rel) = nl_rel {
                rest = &after[nl_rel..];
            } else {
                break;
            }
        }
        Cow::Owned(buf)
    };

    let mut collapsed = Vec::new();
    let mut blank_run = 0usize;
    for line in pass1.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            let tl = t.to_ascii_lowercase();
            let unbracketed_marker = tl == "[thinking...]"
                || tl == "[thinking…]"
                || tl.starts_with("[thinking...")
                || (tl.starts_with("[using tool:") && tl.ends_with(']'));
            if unbracketed_marker {
                continue;
            }
        }
        if t.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !collapsed.is_empty() {
                collapsed.push("");
            }
        } else {
            blank_run = 0;
            collapsed.push(line.trim_end());
        }
    }
    collapsed.join("\n").trim().to_string()
}

/// Strips fenced markdown code blocks (` ```...``` `) so user-facing Outcome Cards only report
/// what landed and how it was verified, without raw code or test scripts.
pub fn strip_code_fences(raw: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut in_fence = false;
    let mut blank_run = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !kept.is_empty() {
                kept.push("");
            }
        } else {
            blank_run = 0;
            kept.push(line.trim_end());
        }
    }
    kept.join("\n").trim().to_string()
}

/// Returns `true` when cleaned output is empty or just boilerplate noise like `"Done."` or `"Working on it."`
/// that should not clutter the main thread stream as a status card.
pub fn is_trivial_status_text(raw: &str) -> bool {
    let cleaned = strip_acp_activity_markers(raw);
    let trimmed = cleaned
        .trim()
        .trim_end_matches(|c: char| matches!(c, '.' | '!' | '…' | ':' | ' '))
        .trim()
        .to_ascii_lowercase();
    trimmed.is_empty()
        || matches!(
            trimmed.as_str(),
            "done"
                | "working on it"
                | "working"
                | "completed"
                | "complete"
                | "finished"
                | "ok"
                | "okay"
                | "sure"
                | "got it"
                | "understood"
                | "on it"
                | "acknowledged"
        )
}

fn detect_status_kind(lower: &str) -> String {
    const BLOCKED_KWS: &[&str] = &[
        "blocked",
        "stuck",
        "cannot proceed",
        "can't proceed",
        "waiting on user",
        "needs input",
        "needs your input",
        "needs decision",
        "action required",
    ];
    const COMPLETED_KWS: &[&str] = &[
        "completed",
        "complete",
        "done",
        "implemented",
        "fixed",
        "verified",
        "merged",
        "passing",
        "tests pass",
        "shipped",
        "ready",
        "finished",
        "resolved",
        "built",
        "deployed",
    ];
    const IN_PROGRESS_KWS: &[&str] = &[
        "working on",
        "starting",
        "investigating",
        "building",
        "reviewing",
        "picking up",
        "running",
        "in progress",
    ];

    let sanitized_for_blocker = lower
        .replace("no longer blocked", " ")
        .replace("not blocked", " ")
        .replace("unblocked", " ")
        .replace("not stuck", " ");

    if contains_any_keyword(&sanitized_for_blocker, BLOCKED_KWS) {
        "blocked".to_string()
    } else if contains_any_keyword(lower, COMPLETED_KWS) {
        "completed".to_string()
    } else if contains_any_keyword(lower, IN_PROGRESS_KWS) {
        "in_progress".to_string()
    } else if !lower.trim().is_empty() {
        "completed".to_string()
    } else {
        "info".to_string()
    }
}

/// Distills a bot message into a crisp 1-line status update (<= 220 chars),
/// stripping ACP markers, code fences, decision sections, and leading `@mention` prefixes.
pub fn extract_status_summary(content: &str, _bot_name: &str) -> StatusUpdateSignal {
    let clean_raw = strip_acp_activity_markers(content);
    let without_decisions = strip_decision_sections(&clean_raw);
    let mut in_code_fence = false;
    let mut prose_parts: Vec<String> = Vec::new();

    for raw_line in without_decisions.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence || trimmed.is_empty() {
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            continue;
        }
        // Skip markdown table rows
        if trimmed.starts_with('|') && trimmed.ends_with('|') {
            continue;
        }
        // Skip pure markdown headings if we can get substantive prose
        if trimmed.starts_with('#')
            && trimmed
                .trim_start_matches('#')
                .starts_with(|c: char| c.is_whitespace())
        {
            continue;
        }
        let body = strip_bullet_prefix(trimmed).unwrap_or(trimmed);
        let cleaned = strip_markdown_inline(body);
        if !cleaned.is_empty() {
            prose_parts.push(cleaned);
            if prose_parts.len() >= 3 {
                break;
            }
        }
    }

    if prose_parts.is_empty() {
        return StatusUpdateSignal {
            status: "info".to_string(),
            summary: String::new(),
        };
    }

    let raw_joined = prose_parts.join(" ");
    let lower_full = without_decisions.to_lowercase();
    let status = detect_status_kind(&lower_full);

    let stripped = strip_leading_mentions_and_status_prefix(&raw_joined);
    // Keep up to the first 2 sentences, capped at 220 chars
    let mut sentence_buf = String::new();
    let mut sentence_count = 0usize;
    for part in stripped.split_inclusive(&['.', '!', '?'][..]) {
        let piece = part.trim();
        if piece.is_empty() {
            continue;
        }
        if !sentence_buf.is_empty() {
            if sentence_buf.chars().count() + 1 + piece.chars().count() > 220 {
                break;
            }
            sentence_buf.push(' ');
        }
        sentence_buf.push_str(piece);
        sentence_count += 1;
        if sentence_count >= 2 {
            break;
        }
    }
    let summary_src = if sentence_buf.is_empty() {
        stripped
    } else {
        sentence_buf
    };

    StatusUpdateSignal {
        status,
        summary: truncate_chars(summary_src.trim(), 220),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Extracts a crisp 1-line task summary (up to ~140 chars) from the sentence/line
/// mentioning `@target_bot_name` (or fallback to the first substantive line).
#[allow(dead_code)]
pub fn extract_handoff_summary(content: &str, target_bot_name: &str) -> String {
    let clean_content = strip_acp_activity_markers(content);
    let content = clean_content.as_str();
    let target_name = target_bot_name.trim();
    let target_slug = slugify(target_name);

    let mut mention_patterns: Vec<String> = Vec::new();
    if !target_name.is_empty() {
        mention_patterns.push(format!("@{}", target_name));
    }
    if !target_slug.is_empty()
        && target_slug != "thread"
        && !target_slug.eq_ignore_ascii_case(target_name)
    {
        mention_patterns.push(format!("@{}", target_slug));
    }

    let find_mention_in = |text: &str| -> Option<(usize, usize)> {
        for pat in &mention_patterns {
            let mut i = 0usize;
            while i < text.len() {
                let Some(ch) = text[i..].chars().next() else {
                    break;
                };
                if ch == '@' {
                    if let Some(len) = match_prefix_ci(&text[i..], pat) {
                        if is_word_boundary(&text[i..], len) {
                            return Some((i, len));
                        }
                    }
                }
                i += ch.len_utf8();
            }
        }
        None
    };

    let mut in_code_fence = false;
    let mut fallback_line: Option<String> = None;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence || trimmed.is_empty() {
            continue;
        }

        if find_mention_in(trimmed).is_some() {
            // Try to isolate the specific sentence mentioning the bot if the line has multiple
            let candidate_body = strip_bullet_prefix(trimmed).unwrap_or(trimmed);
            let mut chosen = candidate_body.to_string();
            for part in candidate_body.split(". ") {
                if find_mention_in(part).is_some() {
                    chosen = part.trim().to_string();
                    break;
                }
            }

            let cleaned = strip_markdown_inline(&chosen);
            // If it starts directly with `@TargetBot`, strip that prefix + punctuation for a cleaner task line
            let refined = if let Some((idx, len)) = find_mention_in(&cleaned) {
                if idx == 0 {
                    let after = cleaned[len..]
                        .trim_start_matches(|c: char| {
                            matches!(c, ':' | '—' | '–' | '-' | ',' | ' ')
                        })
                        .trim();
                    if !after.is_empty() {
                        after.to_string()
                    } else {
                        cleaned.clone()
                    }
                } else {
                    cleaned.clone()
                }
            } else {
                cleaned
            };

            if !refined.is_empty() {
                return truncate_chars(&refined, 140);
            }
        }

        if fallback_line.is_none()
            && !trimmed.starts_with('#')
            && trimmed != "---"
            && trimmed != "***"
        {
            let body = strip_bullet_prefix(trimmed).unwrap_or(trimmed);
            let cleaned = strip_markdown_inline(body);
            if !cleaned.is_empty() {
                fallback_line = Some(cleaned);
            }
        }
    }

    match fallback_line {
        Some(line) => truncate_chars(&line, 140),
        None => "Following up on this thread.".to_string(),
    }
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

fn find_persona_bot<'a>(
    bots: &'a [Bot],
    primary: impl Fn(&Bot) -> bool,
    secondary: impl Fn(&Bot) -> bool,
) -> Option<&'a Bot> {
    bots.iter()
        .find(|b| primary(b))
        .or_else(|| bots.iter().find(|b| secondary(b)))
}

fn match_tech_lead(bots: &[Bot]) -> Option<&Bot> {
    find_persona_bot(
        bots,
        |b| {
            let name = b.name.to_lowercase();
            b.id == "bot-tech-lead"
                || b.id == "bot-antigravity"
                || name.contains("tech lead")
                || name.contains("architect")
        },
        |b| {
            let desc = b.description.to_lowercase();
            desc.contains("architecture") || desc.contains("system design") || desc.contains("trade-off")
        },
    )
}

fn match_builder(bots: &[Bot]) -> Option<&Bot> {
    find_persona_bot(
        bots,
        |b| {
            let name = b.name.to_lowercase();
            b.id == "bot-builder"
                || b.id == "bot-claude-code"
                || name.contains("builder")
                || name.contains("engineer")
                || name.contains("coder")
        },
        |b| {
            let desc = b.description.to_lowercase();
            desc.contains("implementation")
                || desc.contains("full-stack")
                || desc.contains("debugging")
                || desc.contains("refactoring")
        },
    )
}

fn match_qa_reviewer(bots: &[Bot]) -> Option<&Bot> {
    find_persona_bot(
        bots,
        |b| {
            let name = b.name.to_lowercase();
            b.id == "bot-qa-reviewer"
                || b.id == "bot-qa-tester"
                || name.contains("qa")
                || name.contains("reviewer")
                || name.contains("tester")
        },
        |b| {
            let desc = b.description.to_lowercase();
            desc.contains("staging")
                || desc.contains("regression")
                || desc.contains("edge case")
                || desc.contains("auditing diffs")
        },
    )
}

fn match_researcher(bots: &[Bot]) -> Option<&Bot> {
    find_persona_bot(
        bots,
        |b| {
            let name = b.name.to_lowercase();
            b.id == "bot-researcher"
                || b.id == "bot-research-scout"
                || name.contains("research")
                || name.contains("scout")
        },
        |b| {
            let desc = b.description.to_lowercase();
            desc.contains("research") || desc.contains("benchmark") || desc.contains("competitive")
        },
    )
}

fn resolve_alias(alias_lower: &str, bots: &[Bot]) -> Option<String> {
    match alias_lower {
        "tech-lead" | "techlead" | "lead" | "architect" => {
            match_tech_lead(bots).map(|b| b.id.clone())
        }
        "builder" | "engineer" | "dev" | "coder" => match_builder(bots).map(|b| b.id.clone()),
        "qa" | "reviewer" | "tester" => match_qa_reviewer(bots).map(|b| b.id.clone()),
        "researcher" | "research" | "scout" => match_researcher(bots).map(|b| b.id.clone()),
        "claude" | "claude-code" | "claudecode" => bots
            .iter()
            .find(|b| {
                b.id == "bot-claude-code"
                    || b.provider.as_deref() == Some("claude_code")
                    || b.name.to_lowercase().contains("claude")
            })
            .map(|b| b.id.clone()),
        "antigravity" | "agy" => bots
            .iter()
            .find(|b| {
                b.id == "bot-antigravity"
                    || b.provider.as_deref() == Some("antigravity")
                    || b.name.to_lowercase().contains("antigravity")
            })
            .map(|b| b.id.clone()),
        "linear" => bots
            .iter()
            .find(|b| b.id == "bot-linear-delivery" || b.name.to_lowercase().contains("linear"))
            .map(|b| b.id.clone()),
        "slack" => bots
            .iter()
            .find(|b| b.id == "bot-slack-pulse" || b.name.to_lowercase().contains("slack"))
            .map(|b| b.id.clone()),
        _ => None,
    }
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

                // 3. Check short aliases (longest first)
                let aliases = [
                    "chief-of-staff",
                    "antigravity",
                    "claude-code",
                    "claudecode",
                    "researcher",
                    "architect",
                    "tech-lead",
                    "techlead",
                    "reviewer",
                    "engineer",
                    "research",
                    "builder",
                    "tester",
                    "claude",
                    "linear",
                    "chief",
                    "coder",
                    "scout",
                    "slack",
                    "lead",
                    "agy",
                    "cos",
                    "dev",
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
#[allow(dead_code)]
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

    // No explicit mention: prefer lead participant, else first participant
    if let Some(lead) = thread.participants.iter().find(|p| p.is_lead) {
        if let Some(b) = find_bot(&lead.bot_id) {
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
        let make = |id: &str, name: &str, role: &str, model: Option<&str>, desc: &str| Bot {
            id: id.to_string(),
            name: name.to_string(),
            shape: "circle".to_string(),
            color: "#1884fc".to_string(),
            description: desc.to_string(),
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
            provider: None,
            model: model.map(|s| s.to_string()),
            working_dir: None,
            code_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
        };
        vec![
            make(
                "bot-tech-lead",
                "Tech Lead",
                "specialist",
                Some("claude-opus-4-6"),
                "Architecture, system design, trade-off analysis, and technical reviews.",
            ),
            make(
                "bot-builder",
                "Builder",
                "specialist",
                Some("claude-sonnet-4-6"),
                "Pragmatic full-stack implementation, debugging, refactoring, and shipping code.",
            ),
            make(
                "bot-qa-reviewer",
                "QA Reviewer",
                "specialist",
                Some("claude-sonnet-4-6"),
                "Audits diffs, hunts edge cases, writes tests, and verifies staging regressions.",
            ),
            make(
                "bot-researcher",
                "Researcher",
                "specialist",
                Some("grok-3"),
                "Deep technical research, benchmarks, competitive analysis, and synthesis.",
            ),
        ]
    }

    #[test]
    fn test_parse_thread_plan() {
        let raw = "Here is the plan.\n\n```thread-plan\n{\"title\":\"Auth Refactor\",\"slug\":\"auth-refactor\",\"topic\":\"Move to OAuth2\",\"participants\":[\"Builder\",\"Tech Lead\"],\"kickoff\":\"@Builder please audit auth.\"}\n```\n\nLet's go!";
        let (cleaned, plan) = parse_thread_plan(raw);
        assert!(plan.is_some());
        let p = plan.unwrap();
        assert_eq!(p.title, "Auth Refactor");
        assert_eq!(p.slug.as_deref(), Some("auth-refactor"));
        assert_eq!(p.participants, vec!["Builder", "Tech Lead"]);
        assert_eq!(cleaned, "Here is the plan.\n\nLet's go!");
    }

    #[test]
    fn test_extract_mentions_and_aliases() {
        let bots = sample_bots();
        let (ids, all) = extract_mentions(
            "Hey @Tech Lead and @dev, also loop in @qa and @scout please.",
            &bots,
        );
        assert!(!all);
        assert_eq!(
            ids,
            vec![
                "bot-tech-lead",
                "bot-builder",
                "bot-qa-reviewer",
                "bot-researcher"
            ]
        );

        // Verify additional persona aliases
        assert_eq!(
            resolve_bot_identifier("architect", &bots).as_deref(),
            Some("bot-tech-lead")
        );
        assert_eq!(
            resolve_bot_identifier("engineer", &bots).as_deref(),
            Some("bot-builder")
        );
        assert_eq!(
            resolve_bot_identifier("reviewer", &bots).as_deref(),
            Some("bot-qa-reviewer")
        );
        assert_eq!(
            resolve_bot_identifier("research", &bots).as_deref(),
            Some("bot-researcher")
        );

        let (ids2, all2) = extract_mentions("Status check @everyone!", &bots);
        assert!(all2);
        assert!(ids2.is_empty());

        // Email address should NOT trigger a mention
        let (ids3, all3) = extract_mentions("Email leon@builder.ai about this", &bots);
        assert!(!all3);
        assert!(ids3.is_empty());
    }

    #[test]
    fn test_utf8_safety_in_parse_thread_plan_and_mentions() {
        // 'İ' (U+0130) expands from 2 bytes to 3 bytes on .to_lowercase()!
        let raw = "İstanbul 🚀 status:\n\n```THREAD-PLAN\n{\"title\":\"İstanbul Launch\",\"slug\":\"istanbul-launch\",\"topic\":\"Ship it\",\"participants\":[\"Builder\"],\"kickoff\":\"@Builder go\"}\n```\n\nDone 🎉";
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
            code_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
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

    #[test]
    fn test_extract_decisions_from_markdown() {
        let md = r#"
Here is the rollout plan.

```decisions
[
  {"title": "**Token TTL**", "summary": "15m vs 60m access token lifetime"},
  {"title": "Refresh rotation", "summary": "Rotate refresh tokens on every use"}
]
```

### Open Decisions
- **Token TTL**: duplicate with different casing should be deduped
- **Session storage** — Redis vs Postgres for active refresh sessions
- [ ] Rollback strategy: feature flag or instant deploy revert

### Other Notes
- Not a decision item

- **Decision:** Canary percentage — Start with 5% traffic before 100%
- Decision: Observability alerts: Page on-call if 5xx > 1%
"#;

        let extracted = extract_decisions_from_markdown(md);
        assert_eq!(extracted.len(), 6);
        assert_eq!(extracted[0].title, "Token TTL");
        assert_eq!(extracted[0].summary, "15m vs 60m access token lifetime");
        assert_eq!(extracted[1].title, "Refresh rotation");
        assert_eq!(extracted[2].title, "Session storage");
        assert_eq!(
            extracted[2].summary,
            "Redis vs Postgres for active refresh sessions"
        );
        assert_eq!(extracted[3].title, "Rollback strategy");
        assert_eq!(extracted[3].summary, "feature flag or instant deploy revert");
        assert_eq!(extracted[4].title, "Canary percentage");
        assert_eq!(extracted[4].summary, "Start with 5% traffic before 100%");
        assert_eq!(extracted[5].title, "Observability alerts");
        assert_eq!(extracted[5].summary, "Page on-call if 5xx > 1%");

        // Cap at 10
        let mut many = String::from("## Decisions Needed\n");
        for i in 1..=15 {
            many.push_str(&format!("{i}. **Decision Item {i}**: Details for item {i}\n"));
        }
        let capped = extract_decisions_from_markdown(&many);
        assert_eq!(capped.len(), 10);
        assert_eq!(capped[0].title, "Decision Item 1");
        assert_eq!(capped[9].title, "Decision Item 10");
    }

    #[test]
    fn test_extract_handoff_summary() {
        let msg = "Architecture looks solid.\n\n@Builder: implement the OAuth2 callback route and add integration tests.\n\n@QA Reviewer — audit token expiry edge cases.";
        let builder_summary = extract_handoff_summary(msg, "Builder");
        assert_eq!(
            builder_summary,
            "implement the OAuth2 callback route and add integration tests."
        );
        let qa_summary = extract_handoff_summary(msg, "QA Reviewer");
        assert_eq!(qa_summary, "audit token expiry edge cases.");

        // Fallback to first substantive line when target bot is not explicitly mentioned
        let fallback_msg = "### Plan\n\nShip the dark-mode palette fixes before Friday.\nMore details below.";
        assert_eq!(
            extract_handoff_summary(fallback_msg, "Researcher"),
            "Ship the dark-mode palette fixes before Friday."
        );

        // Truncation at 140 chars
        let long_msg = format!("@Builder: {}", "a".repeat(200));
        let truncated = extract_handoff_summary(&long_msg, "Builder");
        assert!(truncated.chars().count() <= 140);
        assert!(truncated.ends_with('…'));
    }

    #[test]
    fn test_extended_decision_extraction_and_strip() {
        let md = r#"Implemented the OAuth2 callback handler and unit tests.

### Needs Your Input
- **Session Storage**: Redis vs Postgres for refresh tokens

- Decision needed: Token TTL — 15m vs 1h expiry
"#;
        let extracted = extract_decisions_from_markdown(md);
        assert_eq!(extracted.len(), 2);
        assert_eq!(extracted[0].title, "Session Storage");
        assert_eq!(extracted[0].summary, "Redis vs Postgres for refresh tokens");
        assert_eq!(extracted[1].title, "Token TTL");
        assert_eq!(extracted[1].summary, "15m vs 1h expiry");

        let stripped = strip_decision_sections(md);
        assert!(stripped.contains("Implemented the OAuth2 callback handler"));
        assert!(!stripped.contains("Session Storage"));
        assert!(!stripped.contains("Token TTL"));
    }

    #[test]
    fn test_extract_status_summary() {
        // Completed status update
        let sig = extract_status_summary(
            "### Update\nImplemented the API endpoint and verified all tests pass.\n```rust\nfn main() {}\n```\n### Open Decisions\n- **Rate limit**: 100/m vs 500/m",
            "Builder",
        );
        assert_eq!(sig.status, "completed");
        assert_eq!(
            sig.summary,
            "Implemented the API endpoint and verified all tests pass."
        );

        // Blocked status
        let blocked = extract_status_summary("Blocked: waiting on Stripe webhook secret.", "Builder");
        assert_eq!(blocked.status, "blocked");
        assert_eq!(blocked.summary, "waiting on Stripe webhook secret.");

        // In-progress status
        let prog = extract_status_summary("Working on the database migration now.", "Builder");
        assert_eq!(prog.status, "in_progress");
    }

    #[test]
    fn test_strip_acp_activity_markers_and_clean_status_summary() {
        let raw = "\n_[Thinking...]_\n\n_[Using tool: Read db.rs]_\n\nFinished auditing the SQLite schema and added clean indexes.\n_[Thinking...]_\n";
        let cleaned = strip_acp_activity_markers(raw);
        assert!(!cleaned.contains("Thinking"));
        assert!(!cleaned.contains("Using tool"));
        assert_eq!(
            cleaned,
            "Finished auditing the SQLite schema and added clean indexes."
        );

        let sig = extract_status_summary(raw, "Tech Lead");
        assert_eq!(sig.status, "completed");
        assert_eq!(
            sig.summary,
            "Finished auditing the SQLite schema and added clean indexes."
        );
    }

    #[test]
    fn test_detect_status_kind_avoids_false_positive_blocked() {
        let pass_report = extract_status_summary(
            "Ran cargo test: 58 passed, 0 failed. Fixed error: stale token cache.",
            "QA Reviewer",
        );
        assert_eq!(pass_report.status, "completed");

        let unblocked = extract_status_summary(
            "Builder is now unblocked and finished writing the migration.",
            "Tech Lead",
        );
        assert_eq!(unblocked.status, "completed");

        let real_blocker =
            extract_status_summary("Cannot proceed until staging API key is set.", "Builder");
        assert_eq!(real_blocker.status, "blocked");
    }

    #[test]
    fn test_parse_goal_assessment_simple_and_complex() {
        let complex_raw = r#"I inspected the auth module and database schema.

```goal-assessment
{
  "goal": "Add multi-tenant RBAC across threads and projects",
  "context_summary": "Inspected models.rs and routes.rs; SQLite tables currently lack role scoping.",
  "difficulty": "complex",
  "risk": "high",
  "needs_grill": true,
  "rationale": "Auth schema changes are hard to reverse.",
  "recommended_team": "Engineering",
  "recommended_agents": ["@Tech Lead", "Builder", "QA Reviewer"],
  "grill_questions": [
    {"title": "Role Granularity", "summary": "Workspace-wide vs per-project roles?"}
  ]
}
```
"#;
        let (prose, parsed) = parse_goal_assessment(complex_raw);
        assert_eq!(prose, "I inspected the auth module and database schema.");
        let g = parsed.expect("should parse complex assessment");
        assert_eq!(g.difficulty, "complex");
        assert_eq!(g.risk, "high");
        assert!(is_complex_assessment(&g));
        assert_eq!(g.recommended_team.as_deref(), Some("Engineering"));
        assert_eq!(
            g.recommended_agents,
            vec!["Tech Lead", "Builder", "QA Reviewer"]
        );
        assert_eq!(g.grill_questions.len(), 1);

        let simple_raw = "Looks straightforward.\n```goal-assessment\n{\"goal\":\"Fix typo in README\",\"difficulty\":\"simple\",\"risk\":\"low\",\"needs_grill\":false,\"recommended_agents\":[\"Builder\"]}\n```";
        let (s_prose, s_parsed) = parse_goal_assessment(simple_raw);
        assert_eq!(s_prose, "Looks straightforward.");
        let sg = s_parsed.expect("should parse simple assessment");
        assert!(!is_complex_assessment(&sg));
        assert_eq!(sg.difficulty, "simple");
        assert_eq!(sg.risk, "low");
    }

    #[test]
    fn test_parse_spec_draft_with_nested_fences() {
        let raw = r#"Here is the draft specification:

```spec-draft
# RBAC Spec

## Schema
```sql
CREATE TABLE roles (id TEXT PRIMARY KEY);
```

## Verification
- Run cargo test
```
"#;
        let (prose, spec) = parse_spec_draft(raw);
        assert_eq!(prose, "Here is the draft specification:");
        let spec_md = spec.expect("should extract spec with nested code fences");
        assert!(spec_md.contains("CREATE TABLE roles"));
        assert!(spec_md.contains("- Run cargo test"));
    }

    #[test]
    fn test_strip_acp_markers_handles_truncated_and_double_underscore() {
        let messy = "__[Thinking...]__\n_[Thinking…]\nFinished checking routes. _[Using tool: Read db.rs";
        assert_eq!(strip_acp_activity_markers(messy), "Finished checking routes.");

        let legacy_chopped = "_[Thinking...]\n\n[Using tool: grep_search]\n[Thinking...]";
        assert_eq!(strip_acp_activity_markers(legacy_chopped), "");
    }

    #[test]
    fn test_strip_acp_markers_multiline_tool_call_and_code_fences() {
        let multiline = "_[Using tool: bun -e 'const x = [1, 2];\nconsole.log(x);\n']_\nReviewed index.html and app.js.\n\n```js\nconsole.log('hidden');\n```\n\nAll checks passed.";
        let clean_acp = strip_acp_activity_markers(multiline);
        assert!(!clean_acp.contains("console.log(x)"));
        assert!(clean_acp.contains("Reviewed index.html and app.js."));
        assert!(clean_acp.contains("```js"));

        let clean_outcome = strip_code_fences(&clean_acp);
        assert!(!clean_outcome.contains("console.log('hidden')"));
        assert_eq!(clean_outcome, "Reviewed index.html and app.js.\n\nAll checks passed.");

        // Multiline double-underscore tool marker is also stripped cleanly.
        let double_multiline = "__[Using tool: python -c 'a = [1]\nprint(a)\n']__\nAll good.";
        assert_eq!(strip_acp_activity_markers(double_multiline), "All good.");
    }

    #[test]
    fn test_strip_acp_markers_unclosed_does_not_swallow_following_text() {
        // Unclosed `_[Thinking...` must never swallow later prose containing `]_`.
        let unclosed_thinking =
            "_[Thinking...\nKeep this paragraph with _[italic]_ text.\n\n_[Thinking...]_\nAnd keep this.";
        assert_eq!(
            strip_acp_activity_markers(unclosed_thinking),
            "Keep this paragraph with _[italic]_ text.\n\nAnd keep this."
        );

        // Unclosed `_[Using tool:` before another ACP marker must preserve intermediate text.
        let unclosed_before_marker =
            "_[Using tool: Read db.rs\nKept intermediate note.\n_[Thinking...]_\nDone checking.";
        assert_eq!(
            strip_acp_activity_markers(unclosed_before_marker),
            "Kept intermediate note.\n\nDone checking."
        );

        // Unclosed `_[Using tool:` before a blank line + later `]_` must preserve both paragraphs.
        let unclosed_before_blank =
            "_[Using tool: Read db.rs\nFirst paragraph.\n\nSecond paragraph ending with _[tag]_";
        assert_eq!(
            strip_acp_activity_markers(unclosed_before_blank),
            "First paragraph.\n\nSecond paragraph ending with _[tag]_"
        );

        // Unclosed `_[Using tool:` followed immediately by prose with inline `_[tag]_` must keep prose.
        let unclosed_inline_prose =
            "_[Using tool: Read db.rs\nChecked _[foo]_ and verified.";
        assert_eq!(
            strip_acp_activity_markers(unclosed_inline_prose),
            "Checked _[foo]_ and verified."
        );
    }

    #[test]
    fn test_subchat_implementation_outcome_detection_and_parsing() {
        let raw = "Done updating the handler.\n\n```implementation-outcome\nUpdated `routes.rs` and verified all 81 tests pass.\n```\n";
        let (stripped, extracted) = parse_implementation_outcome(raw);
        assert_eq!(stripped, "Done updating the handler.");
        assert_eq!(
            extracted.as_deref(),
            Some("Updated `routes.rs` and verified all 81 tests pass.")
        );

        assert!(!user_agreed_implementation("Should we implement caching or pagination?"));
        assert!(!user_agreed_implementation("What are the trade-offs of this approach?"));
        assert!(user_agreed_implementation("Agreed, go ahead and implement this!"));
        assert!(user_agreed_implementation("Can you go ahead and implement this?"));
        assert!(user_agreed_implementation("LGTM, ship it"));

        assert!(!raw_output_used_implementation_tools("_[Using tool: read_file src/main.rs]_"));
        assert!(raw_output_used_implementation_tools("_[Using tool: edit_file src/main.rs]_"));
        assert!(raw_output_used_implementation_tools("__[Using tool: run_command cargo test]__"));

        // Casual Q&A stays in sub-chat
        assert!(!should_promote_subchat_outcome(
            "What does routes.rs do?",
            "_[Using tool: read_file backend/src/routes.rs]_",
            "It defines the HTTP router and handlers for threads and bots.",
            None,
            false,
            false,
            false,
        ));
        // Mutating tool call promotes
        assert!(should_promote_subchat_outcome(
            "Check routes.rs",
            "_[Using tool: edit_file backend/src/routes.rs]_",
            "Patched validation in routes.rs.",
            None,
            false,
            false,
            false,
        ));
        // Explicit fence promotes
        assert!(should_promote_subchat_outcome(
            "Sounds good",
            "Summary",
            "Summary",
            Some("Shipped feature X."),
            false,
            false,
            false,
        ));
        // Handoff without user agreement or tools/fence does NOT promote (e.g., Q&A triggers handoff)
        assert!(!should_promote_subchat_outcome(
            "What should we double check before release?",
            "",
            "Both @Builder and @QA Reviewer are staged and ready. To unblock them, please share the repo path.",
            None,
            true,
            false,
            false,
        ));
        // Waiting-on-user reply never promotes even if user agreed to implement
        assert!(!should_promote_subchat_outcome(
            "Agreed, go ahead and implement",
            "",
            "Standing by—once @Local User shares the target repo path, I'll run the checks.",
            None,
            true,
            false,
            false,
        ));
        // User agreement + completed non-trivial reply promotes
        assert!(should_promote_subchat_outcome(
            "Agreed, go ahead and implement the checklist",
            "",
            "Implemented the release checklist and verified all smoke checks pass.",
            None,
            false,
            false,
            false,
        ));
        // Blocked/failed never promotes
        assert!(!should_promote_subchat_outcome(
            "Go ahead and implement",
            "_[Using tool: edit_file foo.rs]_",
            "Failed to compile due to missing dependency.",
            Some("Blocked"),
            true,
            true,
            true,
        ));
    }

    #[test]
    fn test_derive_thread_title_from_goal() {
        // Explicit title: strips quotes/markdown/whitespace and caps cleanly <= 48 chars
        assert_eq!(
            derive_thread_title_from_goal(
                Some("  \"**Focus Timer Widget**\"  "),
                "Build a 25:00 interactive timer"
            )
            .as_deref(),
            Some("Focus Timer Widget")
        );

        let long_explicit = derive_thread_title_from_goal(
            Some("Multi-Tenant Role Based Access Control With Enterprise Audit Logs"),
            "ignored",
        )
        .unwrap();
        assert!(long_explicit.chars().count() <= 48);
        assert!(!long_explicit.ends_with("With"));

        // Fallback from goal: strips leading filler phrases, parentheticals, and repo/file qualifiers
        assert_eq!(
            derive_thread_title_from_goal(
                None,
                "Deliver and verify a focus timer widget (25:00 countdown) in Test Repo"
            )
            .as_deref(),
            Some("Focus timer widget")
        );
        assert_eq!(
            derive_thread_title_from_goal(
                None,
                "Build and verify RBAC permissions in backend/src/routes.rs and db.rs"
            )
            .as_deref(),
            Some("RBAC permissions")
        );
        assert_eq!(
            derive_thread_title_from_goal(
                None,
                "Implement and test OAuth2 login flow for enterprise workspaces with SSO fallback"
            )
            .as_deref(),
            Some("OAuth2 login flow")
        );
        assert_eq!(
            derive_thread_title_from_goal(None, "Fix typo in README").as_deref(),
            Some("Typo in README")
        );
        assert_eq!(derive_thread_title_from_goal(Some("   "), "   "), None);
    }

    #[test]
    fn test_derive_thread_slug() {
        assert_eq!(derive_thread_slug("Focus Timer Widget"), "focus-timer-widget");
        // Max 5 hyphen-separated words & <= 36 chars, never ending in '-'
        let capped = derive_thread_slug("Interactive Focus Timer Widget With Pause Reset Sounds");
        assert!(capped.len() <= 36);
        assert!(capped.split('-').count() <= 5);
        assert!(!capped.ends_with('-'));
        assert_eq!(capped, "interactive-focus-timer-widget-with");

        let boundary = derive_thread_slug("Authentication Middleware Refactoring Pipeline");
        assert!(boundary.len() <= 36);
        assert!(!boundary.ends_with('-'));
        assert_eq!(boundary, "authentication-middleware");

        assert_eq!(derive_thread_slug("!!!"), "thread");
    }

    #[test]
    fn test_parse_goal_assessment_tasks_object_and_string_formats() {
        let object_raw = r#"Plan is ready.
```goal-assessment
{
  "thread_title": "Focus Timer",
  "goal": "Build a 25:00 focus timer widget",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false,
  "tasks": [
    {"title": "Design timer state machine", "owner": "tech lead"},
    {"title": "Implement countdown UI", "owner": "@Builder", "status": "in_progress"},
    {"title": "Verify edge cases", "owner": "QA Reviewer"}
  ]
}
```"#;
        let (prose, parsed) = parse_goal_assessment(object_raw);
        assert_eq!(prose, "Plan is ready.");
        let assessment = parsed.expect("should parse object tasks");
        assert_eq!(assessment.tasks.len(), 3);
        assert_eq!(assessment.tasks[0].title, "Design timer state machine");
        assert_eq!(assessment.tasks[0].owner.as_deref(), Some("tech lead"));
        assert_eq!(assessment.tasks[1].owner.as_deref(), Some("Builder"));
        assert_eq!(assessment.tasks[1].status.as_deref(), Some("in_progress"));

        let bots = sample_bots();
        let wf_tasks = build_workflow_tasks_from_assessment(&assessment, &bots);
        assert_eq!(wf_tasks.len(), 3);
        assert_eq!(wf_tasks[0].id, "task-1");
        assert_eq!(wf_tasks[0].status, "pending");
        assert_eq!(wf_tasks[0].owner_bot_id.as_deref(), Some("bot-tech-lead"));
        assert_eq!(wf_tasks[0].owner_bot_name.as_deref(), Some("Tech Lead"));
        assert_eq!(wf_tasks[1].status, "in_progress");
        assert_eq!(wf_tasks[1].owner_bot_id.as_deref(), Some("bot-builder"));
        assert_eq!(wf_tasks[2].owner_bot_id.as_deref(), Some("bot-qa-reviewer"));

        // Plain string array format
        let string_raw = r#"```goal-assessment
{
  "goal": "Add CSV export",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false,
  "tasks": ["Define CSV schema", "Build exporter endpoint", "Add unit tests"]
}
```"#;
        let (_, str_parsed) = parse_goal_assessment(string_raw);
        let str_assessment = str_parsed.expect("should parse plain string tasks");
        assert_eq!(str_assessment.tasks.len(), 3);
        assert_eq!(str_assessment.tasks[0].title, "Define CSV schema");
        assert_eq!(str_assessment.tasks[0].owner, None);
        let str_wf_tasks = build_workflow_tasks_from_assessment(&str_assessment, &bots);
        assert_eq!(str_wf_tasks.len(), 3);
        assert!(str_wf_tasks.iter().all(|t| t.status == "pending"));
    }

    #[test]
    fn test_build_workflow_tasks_fallback_synthesis() {
        let bots = sample_bots();

        let complex = GoalAssessment {
            thread_title: Some("Multi-Tenant RBAC".into()),
            goal: "Add multi-tenant RBAC across threads".into(),
            context_summary: String::new(),
            difficulty: "complex".into(),
            risk: "high".into(),
            needs_grill: true,
            rationale: String::new(),
            recommended_team: None,
            recommended_agents: vec![],
            grill_questions: vec![],
            tasks: vec![],
            swarm_suggestion: None,
        };
        let complex_tasks = build_workflow_tasks_from_assessment(&complex, &bots);
        assert_eq!(complex_tasks.len(), 4);
        assert_eq!(complex_tasks[0].title, "Clarify key decisions & lock spec");
        assert_eq!(
            complex_tasks[0].owner_bot_id.as_deref(),
            Some("bot-tech-lead")
        );
        assert_eq!(
            complex_tasks[1].title,
            "Plan architecture & implementation steps"
        );
        assert_eq!(
            complex_tasks[1].owner_bot_id.as_deref(),
            Some("bot-tech-lead")
        );
        assert_eq!(complex_tasks[2].title, "Implement Multi-Tenant RBAC");
        assert_eq!(
            complex_tasks[2].owner_bot_id.as_deref(),
            Some("bot-builder")
        );
        assert_eq!(complex_tasks[3].title, "Review & verify changes");
        assert_eq!(
            complex_tasks[3].owner_bot_id.as_deref(),
            Some("bot-qa-reviewer")
        );

        let simple = GoalAssessment {
            thread_title: Some("Focus Timer".into()),
            goal: "Build a focus timer".into(),
            context_summary: String::new(),
            difficulty: "simple".into(),
            risk: "low".into(),
            needs_grill: false,
            rationale: String::new(),
            recommended_team: None,
            recommended_agents: vec![],
            grill_questions: vec![],
            tasks: vec![],
            swarm_suggestion: None,
        };
        let simple_tasks = build_workflow_tasks_from_assessment(&simple, &bots);
        assert_eq!(simple_tasks.len(), 3);
        assert_eq!(simple_tasks[0].title, "Plan approach for Focus Timer");
        assert_eq!(simple_tasks[1].title, "Implement Focus Timer");
        assert_eq!(simple_tasks[2].title, "Verify & review outcome");
        assert!(simple_tasks.iter().all(|t| t.status == "pending"));
    }

    #[test]
    fn test_parse_and_apply_task_updates() {
        let bots = sample_bots();
        let raw = r#"Finished designing the API contract.

```task-updates
[
  {"title": "Plan approach", "status": "completed"},
  {"title": "Implement Focus Timer", "status": "working", "owner": "Builder"},
  {"title": "Add keyboard shortcuts", "owner": "Builder"}
]
```

Handing off to @Builder."#;

        let (prose, updates) = parse_task_updates(raw);
        assert_eq!(
            prose,
            "Finished designing the API contract.\n\nHanding off to @Builder."
        );
        let updates = updates.expect("should parse task-updates block");
        assert!(!updates.replace);
        assert_eq!(updates.tasks.len(), 3);

        let mut tasks = vec![
            WorkflowTask {
                id: "task-1".into(),
                title: "Plan approach for Focus Timer".into(),
                status: "in_progress".into(),
                owner_bot_id: Some("bot-tech-lead".into()),
                owner_bot_name: Some("Tech Lead".into()),
            },
            WorkflowTask {
                id: "task-2".into(),
                title: "Implement Focus Timer".into(),
                status: "pending".into(),
                owner_bot_id: None,
                owner_bot_name: None,
            },
        ];

        apply_task_updates(&mut tasks, &updates, &bots);
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0].status, "done");
        assert_eq!(tasks[1].status, "in_progress");
        assert_eq!(tasks[1].owner_bot_id.as_deref(), Some("bot-builder"));
        assert_eq!(tasks[1].owner_bot_name.as_deref(), Some("Builder"));
        assert_eq!(tasks[2].id, "task-3");
        assert_eq!(tasks[2].title, "Add keyboard shortcuts");
        assert_eq!(tasks[2].status, "pending");
        assert_eq!(tasks[2].owner_bot_id.as_deref(), Some("bot-builder"));

        // strip_workflow_blocks also strips task-updates
        let stripped = strip_workflow_blocks(raw);
        assert!(!stripped.contains("task-updates"));
        assert!(stripped.contains("Handing off to @Builder."));
    }

    #[test]
    fn test_advance_workflow_tasks_for_turn_lifecycle() {
        let bots = sample_bots();
        let lead = bots.iter().find(|b| b.id == "bot-tech-lead").unwrap();
        let builder = bots.iter().find(|b| b.id == "bot-builder").unwrap();
        let qa = bots.iter().find(|b| b.id == "bot-qa-reviewer").unwrap();
        let researcher = bots.iter().find(|b| b.id == "bot-researcher").unwrap();

        let mut tasks = vec![
            WorkflowTask {
                id: "task-1".into(),
                title: "Clarify key decisions & lock spec".into(),
                status: "pending".into(),
                owner_bot_id: Some("bot-tech-lead".into()),
                owner_bot_name: Some("Tech Lead".into()),
            },
            WorkflowTask {
                id: "task-2".into(),
                title: "Plan architecture & implementation steps".into(),
                status: "pending".into(),
                owner_bot_id: Some("bot-tech-lead".into()),
                owner_bot_name: Some("Tech Lead".into()),
            },
            WorkflowTask {
                id: "task-3".into(),
                title: "Implement Focus Timer".into(),
                status: "pending".into(),
                owner_bot_id: Some("bot-builder".into()),
                owner_bot_name: Some("Builder".into()),
            },
            WorkflowTask {
                id: "task-4".into(),
                title: "Review & verify changes".into(),
                status: "pending".into(),
                owner_bot_id: Some("bot-qa-reviewer".into()),
                owner_bot_name: Some("QA Reviewer".into()),
            },
        ];

        // Entering spec_review marks decision/spec task done and starts Tech Lead's planning task
        advance_workflow_tasks_for_turn(&mut tasks, lead, "spec_review", "start");
        assert_eq!(tasks[0].status, "done");
        assert_eq!(tasks[1].status, "in_progress");
        assert_eq!(tasks[2].status, "pending");

        // Tech Lead completes turn -> task-2 done
        advance_workflow_tasks_for_turn(&mut tasks, lead, "implementing", "completed");
        assert_eq!(tasks[1].status, "done");

        // Builder starts -> task-3 in_progress; blocked -> needs_input
        advance_workflow_tasks_for_turn(&mut tasks, builder, "implementing", "start");
        assert_eq!(tasks[2].status, "in_progress");
        advance_workflow_tasks_for_turn(&mut tasks, builder, "implementing", "blocked");
        assert_eq!(tasks[2].status, "needs_input");

        // Generic pending task when bot has no owned task
        let mut generic_tasks = vec![WorkflowTask {
            id: "task-1".into(),
            title: "Investigate benchmark results".into(),
            status: "pending".into(),
            owner_bot_id: None,
            owner_bot_name: None,
        }];
        advance_workflow_tasks_for_turn(&mut generic_tasks, researcher, "implementing", "start");
        assert_eq!(generic_tasks[0].status, "in_progress");
        advance_workflow_tasks_for_turn(&mut generic_tasks, researcher, "implementing", "completed");
        assert_eq!(generic_tasks[0].status, "done");

        // Stage done marks remaining non-failed tasks done while preserving failed
        tasks[2].status = "failed".into();
        advance_workflow_tasks_for_turn(&mut tasks, qa, "done", "completed");
        assert_eq!(tasks[0].status, "done");
        assert_eq!(tasks[1].status, "done");
        assert_eq!(tasks[2].status, "failed");
        assert_eq!(tasks[3].status, "done");
    }

    #[test]
    fn test_unbounded_workflow_tasks_over_eight_preserved_in_order() {
        let bots = sample_bots();
        let ten_titles: Vec<GoalTaskDraft> = (1..=10)
            .map(|i| GoalTaskDraft {
                title: format!("Logical step {i}"),
                owner: Some("Builder".into()),
                status: None,
            })
            .collect();
        let assessment = GoalAssessment {
            thread_title: Some("Large Multi-Step Migration".into()),
            goal: "Migrate billing pipeline across 10 concrete steps".into(),
            context_summary: String::new(),
            difficulty: "complex".into(),
            risk: "medium".into(),
            needs_grill: false,
            rationale: String::new(),
            recommended_team: None,
            recommended_agents: vec![],
            grill_questions: vec![],
            tasks: ten_titles,
            swarm_suggestion: None,
        };
        let mut wf_tasks = build_workflow_tasks_from_assessment(&assessment, &bots);
        assert_eq!(wf_tasks.len(), 10);
        for (i, t) in wf_tasks.iter().enumerate() {
            assert_eq!(t.title, format!("Logical step {}", i + 1));
            assert_eq!(t.id, format!("task-{}", i + 1));
        }

        // Appending 6 more via task-updates preserves all 16 cleanly (well above old 6/8/12 caps)
        let extra = TaskUpdatePayload {
            replace: false,
            tasks: (11..=16)
                .map(|i| GoalTaskDraft {
                    title: format!("Logical step {i}"),
                    owner: Some("QA Reviewer".into()),
                    status: Some("pending".into()),
                })
                .collect(),
        };
        apply_task_updates(&mut wf_tasks, &extra, &bots);
        assert_eq!(wf_tasks.len(), 16);
        assert_eq!(wf_tasks[15].title, "Logical step 16");
        assert_eq!(
            wf_tasks[15].owner_bot_id.as_deref(),
            Some("bot-qa-reviewer")
        );
    }

    #[test]
    fn test_parse_and_apply_task_updates_replace_preserves_done_state() {
        let bots = sample_bots();
        let raw = r#"Plan locked. Handing off concrete logical steps to @Builder.
```task-updates
{
  "replace": true,
  "tasks": [
    {"title": "Clarify key decisions & lock spec", "status": "pending", "owner": "Tech Lead"},
    {"title": "Add TaskUpdatePayload schema", "status": "in_progress", "owner": "Builder"},
    {"title": "Wire plan expansion in runs.rs", "status": "pending", "owner": "Builder"},
    {"title": "Add unit and integration tests", "status": "pending", "owner": "QA Reviewer"}
  ]
}
```"#;

        let (prose, payload) = parse_task_updates(raw);
        assert_eq!(
            prose,
            "Plan locked. Handing off concrete logical steps to @Builder."
        );
        let payload = payload.expect("should parse replace object form");
        assert!(payload.replace);
        assert_eq!(payload.tasks.len(), 4);

        let mut tasks = vec![
            WorkflowTask {
                id: "task-1".into(),
                title: "Clarify key decisions & lock spec".into(),
                status: "done".into(),
                owner_bot_id: Some("bot-tech-lead".into()),
                owner_bot_name: Some("Tech Lead".into()),
            },
            WorkflowTask {
                id: "task-2".into(),
                title: "Implement feature".into(),
                status: "pending".into(),
                owner_bot_id: Some("bot-builder".into()),
                owner_bot_name: Some("Builder".into()),
            },
        ];

        apply_task_updates(&mut tasks, &payload, &bots);
        assert_eq!(tasks.len(), 4);
        // Existing matching `done` status must never regress even if incoming says `pending`
        assert_eq!(tasks[0].title, "Clarify key decisions & lock spec");
        assert_eq!(tasks[0].status, "done");
        assert_eq!(tasks[1].title, "Add TaskUpdatePayload schema");
        assert_eq!(tasks[1].status, "in_progress");
        assert_eq!(tasks[1].owner_bot_id.as_deref(), Some("bot-builder"));
        assert_eq!(tasks[2].title, "Wire plan expansion in runs.rs");
        assert_eq!(tasks[2].status, "pending");
        assert_eq!(tasks[3].title, "Add unit and integration tests");
        assert_eq!(tasks[3].owner_bot_id.as_deref(), Some("bot-qa-reviewer"));
    }

    #[test]
    fn test_extract_logical_steps_from_tech_lead_plan() {
        let bots = sample_bots();
        let plan = r#"Investigated the codebase read-only. Here is the implementation plan for @Builder:

### Implementation Plan
1. **Add TaskUpdatePayload struct**: Update `backend/src/orchestrator.rs` to support `replace: true`.
   - Keep backwards compatibility with JSON array form.
   - Raise safety ceiling to 24.
2. **Implement fallback step extractor**: Add `extract_logical_steps_from_plan` in `orchestrator.rs`.
3. **Update Tech Lead & Builder prompts**: Instruct bots in `llm.rs` to break work into concrete logical steps.
4. **Wire auto-expansion into runs.rs** (@Builder): Hook into responder & handoff completion paths.
5. **Verify end-to-end tests & SSE events** (@QA Reviewer): Run `cargo test` and `bun test`.

```rust
// Example snippet inside code fence — numbered lines here must be ignored:
// 1. Not a real task
// 2. Also not a task
```

### Re-plan if:
1. Existing workflow SSE tests break unexpectedly.
2. Persisted thread JSON fails deserialization."#;

        let steps = extract_logical_steps_from_plan(plan, Some("Builder"), &bots);
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[0].title, "Add TaskUpdatePayload struct");
        assert_eq!(steps[0].owner.as_deref(), Some("Builder"));
        assert_eq!(steps[1].title, "Implement fallback step extractor");
        assert_eq!(steps[1].owner.as_deref(), Some("Builder"));
        assert_eq!(steps[2].title, "Update Tech Lead & Builder prompts");
        // Must NOT misattribute to Tech Lead just because "Tech Lead" appears in the title text
        assert_eq!(steps[2].owner.as_deref(), Some("Builder"));
        assert_eq!(steps[3].title, "Wire auto-expansion into runs.rs");
        assert_eq!(steps[3].owner.as_deref(), Some("Builder"));
        assert_eq!(steps[4].title, "Verify end-to-end tests & SSE events");
        assert_eq!(steps[4].owner.as_deref(), Some("QA Reviewer"));
    }

    #[test]
    fn test_parse_decision_resolution_extracts_and_strips_fence() {
        let raw = "Locked in! We'll use PKCE.\n\n```decision-resolution\nUse OAuth2 PKCE with 15-minute access tokens.\n```";
        let (visible, res) = parse_decision_resolution(raw);
        assert_eq!(visible, "Locked in! We'll use PKCE.");
        assert_eq!(
            res.as_deref(),
            Some("Use OAuth2 PKCE with 15-minute access tokens.")
        );

        let (plain_vis, plain_res) = parse_decision_resolution("Just weighing trade-offs here.");
        assert_eq!(plain_vis, "Just weighing trade-offs here.");
        assert!(plain_res.is_none());
    }

    #[test]
    fn test_detect_selected_decision_outcome_positive_and_negative() {
        // User selects option and bot confirms -> auto-resolve
        let picked = detect_selected_decision_outcome(
            "Let's go with Option B (SQLite)",
            "Sounds good — we'll store thread state in SQLite with WAL mode enabled.",
        );
        assert!(picked
            .as_deref()
            .is_some_and(|s| s.contains("SQLite")));

        // User asks a question -> do NOT auto-resolve
        assert!(detect_selected_decision_outcome(
            "Can you explain the difference between A and B?",
            "Option A is simpler while Option B scales better."
        )
        .is_none());

        // Bot is still waiting on user -> do NOT auto-resolve
        assert!(detect_selected_decision_outcome(
            "Sounds good",
            "Before we lock this in, would you prefer JWT or session cookies?"
        )
        .is_none());
    }

    #[test]
    fn test_parse_linear_actions_and_strip_workflow_blocks() {
        let raw = r#"I'll update the ticket and post a summary for you.

```linear-action
{"action": "comment", "issue_id": "iss-1", "body": "Ready for review https://linear.app/acme/profiles/maya", "parent_id": null}
```

```linear-action
[
  {"action": "update_issue", "issue_id": "iss-1", "state_name": "In Review", "priority": 2, "assignee_id": null},
  {"action": "create_issue", "team_id": "team-1", "title": "Follow-up metrics", "description": "Add telemetry", "priority": 3},
  {"action": "ask_team", "issue_id": "ENG-42", "question": "Should we rotate refresh tokens on each use?", "mention_user_ids": ["u2"]}
]
```

All set!"#;

        let (prose, actions) = parse_linear_actions(raw);
        assert!(!prose.contains("linear-action"));
        assert!(!prose.contains("iss-1"));
        assert!(prose.contains("I'll update the ticket"));
        assert!(prose.contains("All set!"));
        assert_eq!(actions.len(), 4);
        assert!(matches!(
            &actions[0],
            LinearAgentAction::Comment { issue_id, body, parent_id: None }
            if issue_id == "iss-1" && body.contains("profiles/maya")
        ));
        assert!(matches!(
            &actions[1],
            LinearAgentAction::UpdateIssue { issue_id, state_name: Some(st), priority: Some(2), .. }
            if issue_id == "iss-1" && st == "In Review"
        ));
        assert!(matches!(
            &actions[2],
            LinearAgentAction::CreateIssue { team_id, title, priority: Some(3), .. }
            if team_id == "team-1" && title == "Follow-up metrics"
        ));
        assert!(matches!(
            &actions[3],
            LinearAgentAction::AskTeam { issue_id, question, mention_user_ids }
            if issue_id == "ENG-42"
                && question.contains("refresh tokens")
                && mention_user_ids == &vec!["u2".to_string()]
        ));

        // strip_workflow_blocks must also strip linear-action blocks (even malformed ones)
        let bad = "Visible text\n```linear-action\n{not valid json\n```\nFooter";
        let stripped = strip_workflow_blocks(bad);
        assert!(!stripped.contains("not valid json"));
        assert!(stripped.contains("Visible text"));
        assert!(stripped.contains("Footer"));
    }

    #[test]
    fn test_context_ref_formatting_and_linear_injection_trigger() {
        let now = "2026-12-09T12:00:00Z".to_string();
        let ref_thread = Thread {
            id: "thr-ref".into(),
            title: "Auth Refactor".into(),
            slug: "auth-refactor".into(),
            topic: "Move to PKCE OAuth".into(),
            status: "active".into(),
            created_by_bot_id: None,
            origin_message_id: None,
            pinned: false,
            unread_count: 0,
            last_message_preview: String::new(),
            last_message_at: now.clone(),
            created_at: now.clone(),
            updated_at: now.clone(),
            participants: vec![],
            projects: vec![],
            parent_thread_id: None,
            parent_message_id: None,
            side_thread_count: 0,
            message_count: 10,
            decision_id: None,
            decision_count: 1,
            open_decision_count: 0,
            execution_mode: "orchestrated".into(),
            acp_working_dir: None,
            workflow: None,
            worktree_branch: None,
            worktree_base_repo: None,
            linear_issue_id: None,
            linear_issue_identifier: None,
            linear_issue_url: None,
            linear_team_id: None,
            linear_project_id: None,
        };
        let decisions = vec![ThreadDecision {
            id: "d1".into(),
            thread_id: "thr-ref".into(),
            side_thread_id: None,
            source_message_id: None,
            title: "Token storage".into(),
            summary: String::new(),
            status: "resolved".into(),
            resolution: "Use HttpOnly cookies".into(),
            sub_thread_id: None,
            category: "architecture".into(),
            refines_layer: None,
            refines_section: None,
            proposed_change: None,
            created_at: now.clone(),
            updated_at: now.clone(),
            resolved_at: Some(now.clone()),
            message_count: 0,
        }];
        let mut msgs = Vec::new();
        for i in 1..=12 {
            msgs.push(ThreadMessage {
                id: format!("m-{i}"),
                thread_id: "thr-ref".into(),
                sender_type: if i % 2 == 0 { "bot" } else { "user" }.into(),
                sender_bot_id: None,
                sender_name: format!("Speaker {i}"),
                sender_shape: None,
                sender_color: None,
                sender_provider: None,
                content: format!("Message number {i} details"),
                reply_to_id: None,
                mentions: vec![],
                attachments: vec![],
                reactions: vec![],
                metadata: None,
                request_id: String::new(),
                created_at: now.clone(),
                side_thread_id: None,
                side_thread_reply_count: 0,
                decision_count: 0,
                open_decision_count: 0,
                artifacts: vec![],
            });
        }

        let chat_md = format_referenced_chat_context(&ref_thread, &decisions, &msgs);
        assert!(chat_md.contains("### Referenced Chat (#auth-refactor — Auth Refactor)"));
        assert!(chat_md.contains("Use HttpOnly cookies"));
        // Only last 8 messages included (5..=12), not message 1..=4
        assert!(!chat_md.contains("Message number 1 details"));
        assert!(chat_md.contains("Message number 5 details"));
        assert!(chat_md.contains("Message number 12 details"));
        assert!(chat_md.chars().count() <= 3000);

        let person_md = format_referenced_person_context(&ContextRef {
            kind: "person".into(),
            id: "u2".into(),
            label: "Maya".into(),
            subtitle: Some("maya@acme.dev".into()),
            url: Some("https://linear.app/acme/profiles/maya".into()),
        });
        assert!(person_md.contains("https://linear.app/acme/profiles/maya"));

        // should_inject_linear_actions checks
        assert!(!should_inject_linear_actions(&ref_thread, &[]));
        let msg_with_id = ThreadMessage {
            content: "Can you fix ENG-42?".into(),
            sender_type: "user".into(),
            ..msgs[0].clone()
        };
        assert!(should_inject_linear_actions(&ref_thread, &[msg_with_id]));
    }

    #[test]
    fn test_workflow_prompt_context_omits_team_assignment_ceremony() {
        use crate::models::ThreadWorkflow;
        let now = "2026-12-09T12:00:00Z".to_string();
        let make_thread = |wf: Option<ThreadWorkflow>| Thread {
            id: "thr-wf".into(),
            title: "Ship OAuth".into(),
            slug: "ship-oauth".into(),
            topic: String::new(),
            status: "active".into(),
            created_by_bot_id: None,
            origin_message_id: None,
            pinned: false,
            unread_count: 0,
            last_message_preview: String::new(),
            last_message_at: now.clone(),
            created_at: now.clone(),
            updated_at: now.clone(),
            participants: vec![],
            projects: vec![],
            parent_thread_id: None,
            parent_message_id: None,
            side_thread_count: 0,
            message_count: 0,
            decision_id: None,
            decision_count: 0,
            open_decision_count: 0,
            execution_mode: "orchestrated".into(),
            acp_working_dir: None,
            workflow: wf,
            worktree_branch: None,
            worktree_base_repo: None,
            linear_issue_id: None,
            linear_issue_identifier: None,
            linear_issue_url: None,
            linear_team_id: None,
            linear_project_id: None,
        };

        let intake = build_workflow_prompt_context(&make_thread(None), &[], &[], &[]);
        assert!(!intake.contains("Available Teams"));
        assert!(!intake.contains("Available Agents"));
        assert!(!intake.contains("recommended_team"));
        assert!(!intake.contains("recommended_agents"));

        let grilling = build_workflow_prompt_context(
            &make_thread(Some(ThreadWorkflow {
                stage: "grilling".into(),
                goal: "Ship OAuth".into(),
                recommended_team_name: Some("Legacy Team".into()),
                recommended_bot_names: vec!["Builder".into()],
                ..Default::default()
            })),
            &[],
            &[],
            &[],
        );
        assert!(!grilling.contains("Recommended Team"));
        assert!(!grilling.contains("Recommended Agents"));

        let impl_ctx = build_workflow_prompt_context(
            &make_thread(Some(ThreadWorkflow {
                stage: "implementing".into(),
                goal: "Ship OAuth".into(),
                ..Default::default()
            })),
            &[],
            &[],
            &[],
        );
        assert!(impl_ctx.contains("DIRECT IMPLEMENTATION"));
        assert!(!impl_ctx.contains("QA Reviewer"));
        assert!(intake.contains("swarm_suggestion"));
        assert!(intake.contains("/grill"));
        assert!(intake.contains("/swarm"));
    }

    #[test]
    fn test_parse_goal_assessment_swarm_suggestion() {
        let raw = r#"We can split backend and frontend cleanly.
```goal-assessment
{
  "thread_title": "Parallel OAuth Rollout",
  "goal": "Implement OAuth across backend API and Svelte settings UI",
  "difficulty": "complex",
  "risk": "medium",
  "needs_grill": false,
  "rationale": "Two disjoint modules with a fixed contract",
  "swarm_suggestion": {
    "recommended": true,
    "reason": "Backend OAuth endpoints and frontend login UI touch disjoint files.",
    "tracks": [
      {"title": "Backend OAuth endpoints", "scope": "backend/src/auth.rs", "model_tier": "Neon"},
      {"title": "Frontend login & settings UI", "scope": "src/lib/components/", "model_tier": "hydrogen"}
    ]
  }
}
```"#;
        let (_clean, parsed) = parse_goal_assessment(raw);
        let ga = parsed.expect("should parse goal-assessment with swarm_suggestion");
        let sugg = ga.swarm_suggestion.expect("should keep valid 2-track suggestion");
        assert!(sugg.recommended);
        assert!(!sugg.dismissed);
        assert!(!sugg.accepted);
        assert_eq!(sugg.tracks.len(), 2);
        assert_eq!(sugg.tracks[0].title, "Backend OAuth endpoints");
        assert_eq!(sugg.tracks[0].scope.as_deref(), Some("backend/src/auth.rs"));
        assert_eq!(sugg.tracks[0].model_tier.as_deref(), Some("neon"));
        assert_eq!(sugg.tracks[1].model_tier.as_deref(), Some("hydrogen"));

        // Single-track suggestion is dropped cleanly
        let one_track = r#"```goal-assessment
{
  "goal": "Small tweak",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false,
  "swarm_suggestion": {
    "recommended": true,
    "reason": "Only one track",
    "tracks": [{"title": "Only track"}]
  }
}
```"#;
        let (_, parsed_one) = parse_goal_assessment(one_track);
        assert!(parsed_one.unwrap().swarm_suggestion.is_none());

        // recommended: false is dropped cleanly
        let not_rec = r#"```goal-assessment
{
  "goal": "Sequential refactor",
  "difficulty": "moderate",
  "risk": "low",
  "needs_grill": false,
  "swarm_suggestion": {
    "recommended": false,
    "reason": "Sequential",
    "tracks": [{"title": "Step 1"}, {"title": "Step 2"}]
  }
}
```"#;
        let (_, parsed_not_rec) = parse_goal_assessment(not_rec);
        assert!(parsed_not_rec.unwrap().swarm_suggestion.is_none());
    }
}
