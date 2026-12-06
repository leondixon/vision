#![allow(dead_code)]

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

pub const MAX_PROMPT_LESSONS_CHARS: usize = 2400;
pub const MAX_SINGLE_LESSON_CHARS: usize = 280;

pub const BOT_LESSONS_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS bot_lessons (
    id TEXT PRIMARY KEY,
    bot_id TEXT,
    project_id TEXT,
    polarity TEXT NOT NULL DEFAULT 'negative',
    lesson TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'general',
    source_message_id TEXT,
    source_thread_id TEXT,
    source_excerpt TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    applied_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bot_lessons_bot_enabled ON bot_lessons(bot_id, enabled, updated_at DESC);
";

fn default_negative_polarity() -> String {
    "negative".to_string()
}

fn default_lesson_category() -> String {
    "general".to_string()
}

fn default_true() -> bool {
    true
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotLesson {
    pub id: String,
    pub bot_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    pub polarity: String, // "positive" | "negative"
    pub lesson: String,
    pub category: String,
    pub source_message_id: Option<String>,
    pub source_thread_id: Option<String>,
    pub source_excerpt: String,
    pub enabled: bool,
    pub applied_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CreateLessonReq {
    #[serde(default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default = "default_negative_polarity")]
    pub polarity: String,
    pub lesson: String,
    #[serde(default = "default_lesson_category")]
    pub category: String,
    #[serde(default)]
    pub source_message_id: Option<String>,
    #[serde(default)]
    pub source_thread_id: Option<String>,
    #[serde(default)]
    pub source_excerpt: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UpdateLessonReq {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub bot_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub project_id: Option<Option<String>>,
    pub polarity: Option<String>,
    pub lesson: Option<String>,
    pub category: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EvalRegressionItem {
    pub code: String,
    pub severity: String,
    pub entity_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalSummaryResponse {
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub total_threads: usize,
    pub total_messages: usize,
    pub total_decisions: usize,
    pub open_decisions: usize,
    pub resolved_decisions: usize,
    pub decision_resolution_rate: f64,
    pub total_lessons: usize,
    pub active_lessons: usize,
    pub positive_lessons: usize,
    pub negative_lessons: usize,
    pub positive_lesson_ratio: f64,
    pub regressions_count: usize,
    pub regressions: Vec<EvalRegressionItem>,
}

pub fn normalize_polarity(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "positive" | "pos" | "good" | "reinforce" | "do" | "up" | "thumbs_up" => "positive",
        _ => "negative",
    }
}

pub fn normalize_category(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "general".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn normalize_lesson_key(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn collapse_and_truncate(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let mut out = String::new();
    for _ in 0..max_chars {
        if let Some(ch) = chars.next() {
            out.push(ch);
        } else {
            return out;
        }
    }
    if chars.next().is_some() {
        // Reserve one char for ellipsis if possible
        out.pop();
        out.push('…');
    }
    out
}

/// Formats active (`enabled == true`) lessons into a compact system-prompt block,
/// separating `[DO / Reinforce]` (positive) and `[AVOID / Fix]` (negative) rules
/// and capping total length safely so prompts never bloat.
pub fn format_lessons_for_system_prompt(
    lessons: &[BotLesson],
    max_lessons: usize,
) -> Option<String> {
    if max_lessons == 0 {
        return None;
    }

    let mut positive_lines: Vec<String> = Vec::new();
    let mut negative_lines: Vec<String> = Vec::new();
    let mut seen: HashSet<(&'static str, String)> = HashSet::new();
    let mut selected_count = 0usize;

    for item in lessons {
        if selected_count >= max_lessons {
            break;
        }
        if !item.enabled {
            continue;
        }
        let cleaned = collapse_and_truncate(&item.lesson, MAX_SINGLE_LESSON_CHARS);
        if cleaned.is_empty() {
            continue;
        }

        let polarity = normalize_polarity(&item.polarity);
        let dedupe_key = (polarity, normalize_lesson_key(&cleaned));
        if !seen.insert(dedupe_key) {
            continue;
        }

        let cat = item.category.trim();
        let line = if !cat.is_empty() && !cat.eq_ignore_ascii_case("general") {
            format!("- [{}] {}", cat, cleaned)
        } else {
            format!("- {}", cleaned)
        };

        if polarity == "positive" {
            positive_lines.push(line);
        } else {
            negative_lines.push(line);
        }
        selected_count += 1;
    }

    if positive_lines.is_empty() && negative_lines.is_empty() {
        return None;
    }

    let header = "Learned preferences & corrections from past user feedback:";
    let mut out = String::from(header);
    let mut out_chars = header.chars().count();
    let mut included_any = false;

    let append_section = |out: &mut String,
                          out_chars: &mut usize,
                          title: &str,
                          lines: &[String],
                          included_any: &mut bool| {
        if lines.is_empty() {
            return;
        }
        let Some(first_line) = lines.first() else {
            return;
        };
        let header_chars = 1 + title.chars().count();
        if *out_chars + header_chars + 1 + first_line.chars().count() > MAX_PROMPT_LESSONS_CHARS {
            return;
        }
        out.push('\n');
        out.push_str(title);
        *out_chars += header_chars;
        for line in lines {
            let needed = 1 + line.chars().count();
            if *out_chars + needed > MAX_PROMPT_LESSONS_CHARS {
                break;
            }
            out.push('\n');
            out.push_str(line);
            *out_chars += needed;
            *included_any = true;
        }
    };

    append_section(
        &mut out,
        &mut out_chars,
        "[DO / Reinforce]",
        &positive_lines,
        &mut included_any,
    );
    append_section(
        &mut out,
        &mut out_chars,
        "[AVOID / Fix]",
        &negative_lines,
        &mut included_any,
    );

    if !included_any {
        return None;
    }
    Some(out)
}

// ============================================================================
// Deterministic Anonymizer (no external regex crates)
// ============================================================================

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn is_email_local_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_email_domain_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.')
}

fn is_path_username_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')
}

fn is_word_boundary_before(bytes: &[u8], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = bytes[idx - 1];
    !(prev.is_ascii_alphanumeric() || prev == b'_')
}

fn redact_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        // 1) "Bearer <token>" (case-insensitive)
        if is_word_boundary_before(bytes, i)
            && i + 7 < len
            && bytes[i..i + 6].eq_ignore_ascii_case(b"bearer")
            && (bytes[i + 6] == b' ' || bytes[i + 6] == b'\t')
        {
            let mut j = i + 6;
            while j < len && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            let tok_start = j;
            while j < len && is_token_char(bytes[j]) {
                j += 1;
            }
            // Strip trailing punctuation like '.' or ',' or ')'
            let mut tok_end = j;
            while tok_end > tok_start && matches!(bytes[tok_end - 1], b'.' | b',' | b';' | b':') {
                tok_end -= 1;
            }
            if tok_end - tok_start >= 8 {
                out.push_str(&input[i..tok_start]);
                out.push_str("[REDACTED_TOKEN]");
                i = tok_end;
                continue;
            }
        }

        // 2) Well-known API key / token prefixes
        if is_word_boundary_before(bytes, i) {
            const PREFIXES: &[(&[u8], usize)] = &[
                (b"github_pat_", 8),
                (b"AIza", 12),
                (b"ghp_", 8),
                (b"gho_", 8),
                (b"ghu_", 8),
                (b"ghs_", 8),
                (b"ghr_", 8),
                (b"sk-", 8),
            ];

            let mut matched_end: Option<usize> = None;
            for &(prefix, min_suffix) in PREFIXES {
                if i + prefix.len() < len && &bytes[i..i + prefix.len()] == prefix {
                    let mut j = i + prefix.len();
                    while j < len && is_token_char(bytes[j]) {
                        j += 1;
                    }
                    let mut tok_end = j;
                    while tok_end > i + prefix.len()
                        && matches!(bytes[tok_end - 1], b'.' | b',' | b';' | b':')
                    {
                        tok_end -= 1;
                    }
                    if tok_end - (i + prefix.len()) >= min_suffix {
                        matched_end = Some(tok_end);
                        break;
                    }
                }
            }

            if let Some(tok_end) = matched_end {
                out.push_str("[REDACTED_TOKEN]");
                i = tok_end;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn redact_home_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        let prefix: Option<&[u8]> = if (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            && i + 7 < len
            && &bytes[i..i + 7] == b"/Users/"
        {
            Some(b"/Users/")
        } else if (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            && i + 6 < len
            && &bytes[i..i + 6] == b"/home/"
        {
            Some(b"/home/")
        } else {
            None
        };

        if let Some(pfx) = prefix {
            let user_start = i + pfx.len();
            let mut j = user_start;
            while j < len && is_path_username_char(bytes[j]) {
                j += 1;
            }
            if j > user_start {
                out.push_str(std::str::from_utf8(pfx).unwrap());
                out.push_str("[REDACTED_USER]");
                i = j;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn is_valid_email_domain(domain: &str) -> bool {
    if domain.len() < 4 || domain.starts_with('.') || domain.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        if label.is_empty() || label.starts_with('-') || label.ends_with('-') {
            return false;
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
    }
    let tld = labels.last().unwrap();
    tld.len() >= 2 && tld.len() <= 24 && tld.bytes().all(|b| b.is_ascii_alphabetic())
}

fn redact_emails(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        if is_email_local_char(bytes[i])
            && (i == 0 || !is_email_local_char(bytes[i - 1]))
        {
            let start = i;
            let mut j = i;
            while j < len && is_email_local_char(bytes[j]) {
                j += 1;
            }
            let local_end = j;
            if local_end > start
                && local_end < len
                && bytes[local_end] == b'@'
                && bytes[start] != b'.'
                && bytes[local_end - 1] != b'.'
            {
                let domain_start = local_end + 1;
                let mut k = domain_start;
                while k < len && is_email_domain_char(bytes[k]) {
                    k += 1;
                }
                let mut domain_end = k;
                while domain_end > domain_start && bytes[domain_end - 1] == b'.' {
                    domain_end -= 1;
                }
                if domain_end > domain_start {
                    let domain = &input[domain_start..domain_end];
                    if is_valid_email_domain(domain) {
                        out.push_str("[REDACTED_EMAIL]");
                        i = domain_end;
                        continue;
                    }
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn parse_ipv4_at(bytes: &[u8], start: usize) -> Option<usize> {
    if start > 0 {
        let prev = bytes[start - 1];
        if prev.is_ascii_alphanumeric() || prev == b'.' || prev == b'_' {
            return None;
        }
    }

    let len = bytes.len();
    let mut pos = start;
    for octet_idx in 0..4 {
        let digit_start = pos;
        let mut val: u16 = 0;
        let mut digits = 0usize;
        while pos < len && bytes[pos].is_ascii_digit() {
            digits += 1;
            if digits > 3 {
                return None;
            }
            val = val * 10 + (bytes[pos] - b'0') as u16;
            pos += 1;
        }
        if digits == 0 || val > 255 {
            return None;
        }
        // Reject leading zeros on multi-digit octets like 01.02.03.04 to reduce false positives
        if digits > 1 && bytes[digit_start] == b'0' {
            return None;
        }
        if octet_idx < 3 {
            if pos >= len || bytes[pos] != b'.' {
                return None;
            }
            pos += 1;
        }
    }

    if pos < len {
        let next = bytes[pos];
        if next.is_ascii_alphanumeric() || next == b'_' {
            return None;
        }
        if next == b'.'
            && pos + 1 < len
            && (bytes[pos + 1].is_ascii_alphanumeric() || bytes[pos + 1] == b'_')
        {
            return None;
        }
    }
    Some(pos)
}

fn redact_ipv4(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        if bytes[i].is_ascii_digit() {
            if let Some(end) = parse_ipv4_at(bytes, i) {
                out.push_str("[REDACTED_IP]");
                i = end;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Deterministically redacts emails, `/Users/<name>` & `/home/<name>` home paths,
/// Bearer & common API tokens (`sk-...`, `AIza...`, `ghp_...`, `gho_...`, etc.),
/// and IPv4 addresses without external regex crates.
pub fn anonymize_text(input: &str) -> String {
    use std::borrow::Cow;
    let s1: Cow<'_, str> = if input.len() >= 10 {
        Cow::Owned(redact_tokens(input))
    } else {
        Cow::Borrowed(input)
    };
    let s2: Cow<'_, str> = if s1.contains("/Users/") || s1.contains("/home/") {
        Cow::Owned(redact_home_paths(&s1))
    } else {
        s1
    };
    let s3: Cow<'_, str> = if s2.contains('@') {
        Cow::Owned(redact_emails(&s2))
    } else {
        s2
    };
    if s3.contains('.') && s3.as_bytes().iter().any(u8::is_ascii_digit) {
        redact_ipv4(&s3)
    } else {
        s3.into_owned()
    }
}

/// Safely parses `threads.workflow_json` (when present) into structured workflow/assessment metrics.
pub fn extract_workflow_goal_assessment(workflow_json: Option<&str>) -> Option<Value> {
    let raw = workflow_json?.trim();
    if raw.is_empty() {
        return None;
    }

    let parsed: Value = serde_json::from_str(raw).ok()?;
    let obj = parsed.as_object()?;

    let str_field = |key: &str| -> String {
        obj.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };

    let opt_non_empty_str = |key: &str| -> Option<String> {
        obj.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };

    let stage = str_field("stage");
    let goal = str_field("goal");
    let context_summary = str_field("context_summary");
    let difficulty = str_field("difficulty");
    let risk = str_field("risk");
    let rationale = str_field("rationale");
    let spec_markdown = str_field("spec_markdown");

    // Treat an empty object or unrelated JSON with no workflow fields as absent.
    if stage.is_empty()
        && goal.is_empty()
        && difficulty.is_empty()
        && risk.is_empty()
        && rationale.is_empty()
        && spec_markdown.is_empty()
    {
        return None;
    }

    let needs_grill = obj
        .get("needs_grill")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let team_applied = obj
        .get("team_applied")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let recommended_team_name = opt_non_empty_str("recommended_team_name");
    let recommended_bot_count = obj
        .get("recommended_bot_ids")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .or_else(|| {
            obj.get("recommended_bot_names")
                .and_then(Value::as_array)
                .map(|a| a.len())
        })
        .unwrap_or(0);
    let goal_version = obj
        .get("goal_version")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let spec_approved = opt_non_empty_str("spec_approved_at").is_some();
    let product_promoted = opt_non_empty_str("product_promoted_at").is_some();
    let technical_promoted = opt_non_empty_str("technical_promoted_at").is_some();
    let updated_at = opt_non_empty_str("updated_at");

    let has_goal = !goal.is_empty();
    let has_rationale = !rationale.is_empty();
    let has_spec = !spec_markdown.is_empty();
    let has_assessment =
        !stage.is_empty() && (has_goal || !difficulty.is_empty() || !risk.is_empty() || has_rationale);

    Some(json!({
        "stage": stage,
        "goal": goal,
        "context_summary": context_summary,
        "difficulty": difficulty,
        "risk": risk,
        "needs_grill": needs_grill,
        "rationale": rationale,
        "recommended_team_name": recommended_team_name,
        "recommended_bot_count": recommended_bot_count,
        "team_applied": team_applied,
        "has_goal": has_goal,
        "has_rationale": has_rationale,
        "has_spec": has_spec,
        "spec_approved": spec_approved,
        "goal_version": goal_version,
        "product_promoted": product_promoted,
        "technical_promoted": technical_promoted,
        "has_assessment": has_assessment,
        "updated_at": updated_at,
    }))
}
