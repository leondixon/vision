use crate::db::Database;
use crate::external_integrations::{ExternalIntegrations, LinearIssue};
use crate::models::{AttachedContextItem, Chat};
use crate::routes::AppState;
use crate::team::db as team_db;
use crate::team::models::{
    NewActionCard, TeamChatOutcomeRecord, TeamMessageRecord, TeamPersonaRecord, TeamRunnerInfo,
    TeamWsEvent,
};
use crate::ws::ServerEvent;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::env;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Clone)]
pub struct TeamRunner {
    running_personas: Arc<StdMutex<HashSet<String>>>,
    last_tick_at: Arc<Mutex<Option<String>>>,
    http: reqwest::Client,
    allow_external_llm: bool,
}

/// Panic-safe RAII guard that always removes `persona_id` from `running_personas` on drop.
struct RunningPersonaGuard {
    running_personas: Arc<StdMutex<HashSet<String>>>,
    persona_id: String,
}

impl Drop for RunningPersonaGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = self.running_personas.lock() {
            set.remove(&self.persona_id);
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunnerContext {
    pub recent_outcomes: Vec<TeamChatOutcomeRecord>,
    pub recent_chats: Vec<Chat>,
    pub recent_messages: Vec<TeamMessageRecord>,
    pub existing_ref_codes: HashSet<String>,
    pub open_linear_issues: Vec<LinearIssue>,
}

#[derive(Debug, Clone)]
pub struct PersonaOutput {
    pub text: String,
    pub action_card: Option<NewActionCard>,
}

#[derive(Debug, Deserialize)]
struct LlmResponsePayload {
    text: String,
    #[serde(default)]
    action_card: Option<LlmActionCardPayload>,
}

#[derive(Debug, Deserialize)]
struct LlmActionCardPayload {
    #[serde(default = "default_card_kind")]
    kind: String,
    ref_code: String,
    title: String,
    summary: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    suggested_prompt: String,
    #[serde(default)]
    url: Option<String>,
}

fn default_card_kind() -> String {
    "chat".to_string()
}

impl Default for TeamRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl TeamRunner {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(14))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let disabled_env = env::var("CLANKERS_TEAM_DISABLE_LLM")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        Self {
            running_personas: Arc::new(StdMutex::new(HashSet::new())),
            last_tick_at: Arc::new(Mutex::new(None)),
            http,
            allow_external_llm: !cfg!(test) && !disabled_env,
        }
    }

    pub async fn runner_info(&self) -> TeamRunnerInfo {
        let mut running_persona_ids: Vec<String> = self
            .running_personas
            .lock()
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        running_persona_ids.sort();
        let last_tick_at = self.last_tick_at.lock().await.clone();
        TeamRunnerInfo {
            running_persona_ids,
            last_tick_at,
        }
    }

    pub async fn set_last_tick_now(&self) {
        let mut guard = self.last_tick_at.lock().await;
        *guard = Some(Utc::now().to_rfc3339());
    }

    fn try_acquire(&self, persona_id: &str) -> Option<RunningPersonaGuard> {
        let mut set = self.running_personas.lock().ok()?;
        if set.insert(persona_id.to_string()) {
            Some(RunningPersonaGuard {
                running_personas: self.running_personas.clone(),
                persona_id: persona_id.to_string(),
            })
        } else {
            None
        }
    }

    fn is_persona_running(&self, persona_id: &str) -> bool {
        self.running_personas
            .lock()
            .map(|set| set.contains(persona_id))
            .unwrap_or(false)
    }

    pub fn resolve_reply_persona(
        &self,
        db: &Database,
        requested_persona_id: Option<&str>,
        text: &str,
    ) -> Option<TeamPersonaRecord> {
        let personas = team_db::list_personas(db).ok()?;
        if personas.is_empty() {
            return None;
        }

        if let Some(req_id) = requested_persona_id
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            if let Some(found) = personas.iter().find(|p| p.id == req_id) {
                return Some(found.clone());
            }
        }

        let lower = text.to_lowercase();

        // Explicit @mention by id or name first
        for p in &personas {
            let at_id = format!("@{}", p.id.to_lowercase());
            let at_name = format!("@{}", p.name.to_lowercase());
            if lower.contains(&at_id) || lower.contains(&at_name) {
                return Some(p.clone());
            }
        }

        // Word-boundary name match for any persona
        for p in &personas {
            let name_lower = p.name.to_lowercase();
            if contains_word(&lower, &name_lower) {
                return Some(p.clone());
            }
        }

        // Builtin keyword routing
        if contains_any_word(&lower, &["devon", "tech", "pr", "ws", "websocket", "arch", "backend"]) {
            if let Some(p) = personas.iter().find(|p| p.id == "eng") {
                return Some(p.clone());
            }
        }
        if contains_any_word(&lower, &["sora", "qa", "test", "tests", "a11y", "accessibility", "bug"]) {
            if let Some(p) = personas.iter().find(|p| p.id == "qa") {
                return Some(p.clone());
            }
        }
        if contains_any_word(&lower, &["maya", "pm", "linear", "roadmap", "triage", "priority"]) {
            if let Some(p) = personas.iter().find(|p| p.id == "pm") {
                return Some(p.clone());
            }
        }

        personas
            .iter()
            .find(|p| p.id == "pm")
            .or_else(|| personas.iter().find(|p| p.enabled))
            .or_else(|| personas.first())
            .cloned()
    }

    pub async fn gather_context(
        &self,
        state: &AppState,
        persona: &TeamPersonaRecord,
    ) -> RunnerContext {
        let wants_chats = persona
            .sources
            .iter()
            .any(|s| s.eq_ignore_ascii_case("chats"));

        let recent_outcomes = if wants_chats {
            team_db::list_chat_outcomes(&state.db)
                .unwrap_or_default()
                .into_iter()
                .take(12)
                .collect()
        } else {
            Vec::new()
        };

        let recent_chats = if wants_chats {
            state
                .db
                .list_chats()
                .unwrap_or_default()
                .into_iter()
                .filter(|c| !c.archived)
                .take(12)
                .collect()
        } else {
            Vec::new()
        };

        let all_messages = team_db::list_messages(&state.db).unwrap_or_default();
        let recent_messages: Vec<TeamMessageRecord> = all_messages
            .into_iter()
            .rev()
            .take(10)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();

        let existing_ref_codes = team_db::list_existing_card_ref_codes(&state.db).unwrap_or_default();

        let wants_linear = persona
            .sources
            .iter()
            .any(|s| s.eq_ignore_ascii_case("linear"));

        let open_linear_issues = if wants_linear {
            let settings = state.db.get_settings().unwrap_or_default();
            if ExternalIntegrations::linear_api_key(&settings).is_some() {
                match tokio::time::timeout(
                    Duration::from_secs(6),
                    state.external.list_linear_issues(None, None, &settings),
                )
                .await
                {
                    Ok(Ok(issues)) => issues
                        .into_iter()
                        .filter(|issue| {
                            let st = issue.status.to_lowercase();
                            let closed = st.contains("done")
                                || st.contains("cancel")
                                || st.contains("duplicate")
                                || st.contains("completed");
                            !closed
                                && !existing_ref_codes
                                    .contains(&issue.identifier.trim().to_uppercase())
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        RunnerContext {
            recent_outcomes,
            recent_chats,
            recent_messages,
            existing_ref_codes,
            open_linear_issues,
        }
    }

    pub async fn synthesize(
        &self,
        persona: &TeamPersonaRecord,
        ctx: &RunnerContext,
        user_prompt: Option<&str>,
    ) -> PersonaOutput {
        if self.allow_external_llm {
            if let Some(llm_out) = self.try_llm_synthesize(persona, ctx, user_prompt).await {
                return llm_out;
            }
        }
        synthesize_deterministic(persona, ctx, user_prompt)
    }

    /// Triggers an immediate background proactive check for a single persona.
    /// `is_manual` controls whether cardless "all caught up" check-in messages are posted.
    /// Returns `Ok(true)` if started, `Ok(false)` if already running, or `Err` if persona not found.
    pub async fn trigger_persona_check(
        &self,
        state: AppState,
        persona_id: String,
        is_manual: bool,
    ) -> Result<bool, String> {
        let Some(persona) = team_db::get_persona(&state.db, &persona_id)? else {
            return Err(format!("Persona '{persona_id}' not found"));
        };

        let Some(guard) = self.try_acquire(&persona_id) else {
            return Ok(false);
        };

        let runner = self.clone();
        tokio::spawn(async move {
            let _guard = guard;
            runner
                .execute_persona_check_inner(state, persona, is_manual)
                .await;
        });

        Ok(true)
    }

    #[cfg(test)]
    pub async fn execute_persona_check(
        &self,
        state: AppState,
        persona: TeamPersonaRecord,
        is_manual: bool,
    ) {
        let Some(_guard) = self.try_acquire(&persona.id) else {
            return;
        };
        self.execute_persona_check_inner(state, persona, is_manual)
            .await;
    }

    async fn execute_persona_check_inner(
        &self,
        state: AppState,
        persona: TeamPersonaRecord,
        is_manual: bool,
    ) {
        let persona_id = persona.id.clone();

        if let Ok(Some(updated)) =
            team_db::update_persona_run_state(&state.db, &persona_id, "running", None)
        {
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                    persona: updated,
                }));
        }
        state
            .events
            .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                persona_id: persona_id.clone(),
                running: true,
                detail: Some(format!("{} is scanning connected sources...", persona.name)),
            }));

        let ctx = self.gather_context(&state, &persona).await;
        let output = self.synthesize(&persona, &ctx, None).await;

        if !output.text.trim().is_empty() {
            // Double-check deduplication right before insert against latest DB state
            let latest_refs =
                team_db::list_existing_card_ref_codes(&state.db).unwrap_or_default();
            let card = output.action_card.filter(|c| {
                !latest_refs.contains(&c.ref_code.trim().to_uppercase())
            });
            // On scheduled background ticks, avoid spamming cardless "all caught up" notes
            if is_manual || card.is_some() {
                if let Ok(msg) = team_db::create_message(
                    &state.db,
                    "persona",
                    Some(&persona_id),
                    output.text.trim(),
                    card,
                ) {
                    state
                        .events
                        .publish(ServerEvent::Team(TeamWsEvent::MessageCreated {
                            message: msg,
                        }));
                }
            }
        }

        let finished_at = Utc::now().to_rfc3339();
        if let Ok(Some(updated)) =
            team_db::finish_persona_run_state(&state.db, &persona_id, &finished_at)
        {
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                    persona: updated,
                }));
        }
        state
            .events
            .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                persona_id,
                running: false,
                detail: None,
            }));
    }

    pub fn spawn_reply_task(
        &self,
        state: AppState,
        persona: TeamPersonaRecord,
        user_text: String,
    ) {
        let runner = self.clone();
        tokio::spawn(async move {
            let persona_id = persona.id.clone();
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                    persona_id: persona_id.clone(),
                    running: true,
                    detail: Some(format!("{} is thinking...", persona.name)),
                }));

            let ctx = runner.gather_context(&state, &persona).await;
            let output = runner.synthesize(&persona, &ctx, Some(&user_text)).await;

            let latest_refs =
                team_db::list_existing_card_ref_codes(&state.db).unwrap_or_default();
            let card = output.action_card.filter(|c| {
                !latest_refs.contains(&c.ref_code.trim().to_uppercase())
            });

            if let Ok(reply_msg) = team_db::create_message(
                &state.db,
                "persona",
                Some(&persona_id),
                output.text.trim(),
                card,
            ) {
                state
                    .events
                    .publish(ServerEvent::Team(TeamWsEvent::MessageCreated {
                        message: reply_msg,
                    }));
            }

            // Avoid clearing the UI's running indicator if a proactive check is still active
            if !runner.is_persona_running(&persona_id) {
                state
                    .events
                    .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                        persona_id,
                        running: false,
                        detail: None,
                    }));
            }
        });
    }

    async fn try_llm_synthesize(
        &self,
        persona: &TeamPersonaRecord,
        ctx: &RunnerContext,
        user_prompt: Option<&str>,
    ) -> Option<PersonaOutput> {
        if cfg!(test) {
            return None;
        }
        let gemini_key = env_non_empty("GEMINI_API_KEY");
        let anthropic_key = env_non_empty("ANTHROPIC_API_KEY");
        if gemini_key.is_none() && anthropic_key.is_none() {
            return None;
        }

        let prompt = build_llm_prompt(persona, ctx, user_prompt);
        let raw = if let Some(key) = gemini_key {
            self.call_gemini(&key, &persona.system_prompt, &prompt).await
        } else if let Some(key) = anthropic_key {
            self.call_anthropic(&key, &persona.system_prompt, &prompt)
                .await
        } else {
            None
        }?;

        parse_llm_output(&raw, persona, ctx)
    }

    async fn call_gemini(&self, api_key: &str, system_prompt: &str, prompt: &str) -> Option<String> {
        let model = env_non_empty("CLANKERS_TEAM_GEMINI_MODEL")
            .unwrap_or_else(|| "gemini-2.5-flash".to_string());
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
        );
        let body = json!({
            "systemInstruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": [{
                "role": "user",
                "parts": [{ "text": prompt }]
            }],
            "generationConfig": {
                "temperature": 0.4,
                "maxOutputTokens": 700,
                "responseMimeType": "application/json"
            }
        });

        let resp = self
            .http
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

    async fn call_anthropic(
        &self,
        api_key: &str,
        system_prompt: &str,
        prompt: &str,
    ) -> Option<String> {
        let model = env_non_empty("CLANKERS_TEAM_ANTHROPIC_MODEL")
            .unwrap_or_else(|| "claude-haiku-5-5".to_string());
        let body = json!({
            "model": model,
            "max_tokens": 700,
            "system": system_prompt,
            "messages": [{
                "role": "user",
                "content": prompt
            }]
        });

        let resp = self
            .http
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
}

pub fn is_persona_due(persona: &TeamPersonaRecord, now: DateTime<Utc>) -> bool {
    if !persona.enabled || persona.schedule_minutes <= 0 {
        return false;
    }
    let Some(ref last_run) = persona.last_run_at else {
        return true;
    };
    match DateTime::parse_from_rfc3339(last_run) {
        Ok(dt) => {
            let elapsed = now.signed_duration_since(dt.with_timezone(&Utc));
            elapsed >= ChronoDuration::minutes(persona.schedule_minutes)
        }
        Err(_) => true,
    }
}

pub fn spawn_scheduler(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        // Consume the immediate first tick so startup does not stampede checks at t=0.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            state.team.set_last_tick_now().await;
            let now = Utc::now();
            if let Ok(personas) = team_db::list_personas(&state.db) {
                for persona in personas {
                    if is_persona_due(&persona, now) {
                        let _ = state
                            .team
                            .trigger_persona_check(state.clone(), persona.id, false)
                            .await;
                    }
                }
            }
        }
    })
}

fn env_non_empty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    haystack
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .any(|tok| tok == needle)
}

fn contains_any_word(haystack: &str, words: &[&str]) -> bool {
    words.iter().any(|w| contains_word(haystack, w))
}

fn build_llm_prompt(
    persona: &TeamPersonaRecord,
    ctx: &RunnerContext,
    user_prompt: Option<&str>,
) -> String {
    let mut sections = Vec::new();
    sections.push(format!(
        "You are {} ({}). Respond ONLY with valid JSON matching:\n{{\"text\": string, \"action_card\": null | {{\"kind\": \"linear\"|\"pr\"|\"qa\"|\"chat\", \"ref_code\": string, \"title\": string, \"summary\": string, \"tags\": string[], \"suggested_prompt\": string, \"url\": string|null}}}}",
        persona.name, persona.role
    ));

    if !ctx.existing_ref_codes.is_empty() {
        let mut existing: Vec<&String> = ctx.existing_ref_codes.iter().collect();
        existing.sort();
        sections.push(format!(
            "Already-suggested ref_codes (NEVER repeat any of these in action_card.ref_code): {}",
            existing
                .into_iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    if !ctx.open_linear_issues.is_empty() {
        let issues_text: Vec<String> = ctx
            .open_linear_issues
            .iter()
            .take(10)
            .map(|i| {
                format!(
                    "- {} [{} | {}] {} (labels: {}) url={}",
                    i.identifier,
                    i.status,
                    i.priority,
                    i.title,
                    i.labels.join(","),
                    i.url
                )
            })
            .collect();
        sections.push(format!("Open Linear issues (not yet suggested):\n{}", issues_text.join("\n")));
    }

    if !ctx.recent_outcomes.is_empty() {
        let outcomes_text: Vec<String> = ctx
            .recent_outcomes
            .iter()
            .take(8)
            .map(|o| {
                format!(
                    "- chat={} status={} title=\"{}\" project={} summary={}",
                    o.chat_id,
                    o.status,
                    o.title,
                    o.project_name.as_deref().unwrap_or("none"),
                    o.summary.as_deref().unwrap_or("")
                )
            })
            .collect();
        sections.push(format!("Recent Clankers chat outcomes:\n{}", outcomes_text.join("\n")));
    }

    if !ctx.recent_chats.is_empty() {
        let chats_text: Vec<String> = ctx
            .recent_chats
            .iter()
            .take(6)
            .map(|c| format!("- {} ({}): {}", c.id, c.title, c.last_message_preview))
            .collect();
        sections.push(format!("Recent local chats:\n{}", chats_text.join("\n")));
    }

    if !ctx.recent_messages.is_empty() {
        let msgs_text: Vec<String> = ctx
            .recent_messages
            .iter()
            .rev()
            .take(5)
            .rev()
            .map(|m| {
                format!(
                    "- {}: {}",
                    m.persona_id.as_deref().unwrap_or(&m.author_kind),
                    truncate_chars(&m.text, 120)
                )
            })
            .collect();
        sections.push(format!("Recent team feed messages:\n{}", msgs_text.join("\n")));
    }

    if let Some(user_msg) = user_prompt {
        sections.push(format!(
            "The user just messaged the team: \"{}\"\nReply concisely (1-3 sentences) in character. Include an action_card only if suggesting a concrete, non-duplicate coding/QA/review task.",
            user_msg
        ));
    } else {
        sections.push(
            "Run a proactive check. Surface ONE high-value, non-duplicate action_card from the Linear issues or recent chats above, or set action_card to null if nothing new warrants a card.".to_string(),
        );
    }

    sections.join("\n\n")
}

fn strip_code_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest
            .split_once('\n')
            .map(|(_, body)| body)
            .unwrap_or(rest);
        after_lang.trim().strip_suffix("```").unwrap_or(after_lang).trim()
    } else {
        trimmed
    }
}

fn sanitize_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn parse_llm_output(
    raw: &str,
    persona: &TeamPersonaRecord,
    ctx: &RunnerContext,
) -> Option<PersonaOutput> {
    let cleaned = strip_code_fences(raw);
    let parsed: LlmResponsePayload = serde_json::from_str(cleaned).ok()?;
    let text = parsed.text.trim().to_string();
    if text.is_empty() {
        return None;
    }

    let action_card = parsed.action_card.and_then(|c| {
        let ref_code = c.ref_code.trim().to_string();
        if ref_code.is_empty()
            || ctx.existing_ref_codes.contains(&ref_code.to_uppercase())
        {
            return None;
        }
        let kind = match c.kind.trim().to_lowercase().as_str() {
            "linear" => "linear",
            "pr" => "pr",
            "qa" => "qa",
            _ => "chat",
        }
        .to_string();

        let matched_issue = ctx
            .open_linear_issues
            .iter()
            .find(|i| i.identifier.eq_ignore_ascii_case(&ref_code));

        let url = c
            .url
            .and_then(|u| sanitize_http_url(&u))
            .or_else(|| {
                matched_issue
                    .map(|i| i.url.as_str())
                    .and_then(sanitize_http_url)
            });

        let suggested_prompt = if c.suggested_prompt.trim().is_empty() {
            format!("Let's work on {}: {} — {}", ref_code, c.title.trim(), c.summary.trim())
        } else {
            c.suggested_prompt.trim().to_string()
        };

        let ctx_kind = if kind == "linear" { "linear" } else { "custom" };
        let context_item = AttachedContextItem {
            id: format!("team:{}:{}", kind, ref_code),
            kind: ctx_kind.to_string(),
            ref_id: ref_code.clone(),
            title: format!("{} {}", ref_code, c.title.trim()),
            subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
            url,
            snippet: format!(
                "{}: {}\n{}",
                ref_code,
                c.title.trim(),
                c.summary.trim()
            ),
            metadata: None,
        };

        Some(NewActionCard {
            id: None,
            kind,
            ref_code,
            title: c.title.trim().to_string(),
            summary: c.summary.trim().to_string(),
            tags: c.tags,
            suggested_prompt,
            context_item: Some(context_item),
        })
    });

    Some(PersonaOutput { text, action_card })
}

fn persona_archetype(persona: &TeamPersonaRecord) -> &'static str {
    let id = persona.id.to_lowercase();
    let role = persona.role.to_lowercase();
    if id == "qa" || role.contains("qa") || role.contains("quality") || role.contains("test") {
        "qa"
    } else if id == "eng"
        || role.contains("tech")
        || role.contains("eng")
        || role.contains("lead")
        || role.contains("arch")
        || role.contains("dev")
    {
        "eng"
    } else if id == "pm" || role.contains("pm") || role.contains("product") {
        "pm"
    } else {
        "custom"
    }
}

fn pick_best_linear_issue<'a>(
    persona: &TeamPersonaRecord,
    issues: &'a [LinearIssue],
) -> Option<&'a LinearIssue> {
    if issues.is_empty() {
        return None;
    }
    let archetype = persona_archetype(persona);
    issues.iter().max_by_key(|issue| {
        let mut score: i32 = 0;
        let hay = format!(
            "{} {} {} {}",
            issue.title,
            issue.description,
            issue.status,
            issue.labels.join(" ")
        )
        .to_lowercase();
        let prio = issue.priority.to_lowercase();
        if prio.contains("urgent") {
            score += 40;
        } else if prio.contains("high") {
            score += 25;
        } else if prio.contains("medium") {
            score += 10;
        }

        match archetype {
            "qa" => {
                if hay.contains("bug") || hay.contains("qa") || hay.contains("test") || hay.contains("a11y") {
                    score += 35;
                }
            }
            "eng" => {
                if hay.contains("backend")
                    || hay.contains("api")
                    || hay.contains("ws")
                    || hay.contains("reliability")
                    || hay.contains("perf")
                    || hay.contains("refactor")
                {
                    score += 35;
                }
            }
            "pm" => {
                if hay.contains("todo") || hay.contains("unblock") || hay.contains("ux") || hay.contains("feature") {
                    score += 30;
                }
            }
            _ => {}
        }
        score
    })
}

fn card_from_linear_issue(persona: &TeamPersonaRecord, issue: &LinearIssue) -> NewActionCard {
    let mut tags = issue.labels.clone();
    if tags.is_empty() {
        if !issue.status.trim().is_empty() {
            tags.push(issue.status.clone());
        }
        if !issue.priority.trim().is_empty() && !issue.priority.eq_ignore_ascii_case("no priority") {
            tags.push(issue.priority.clone());
        }
    }
    if tags.is_empty() {
        tags.push("Linear".to_string());
    }
    let summary = if issue.description.trim().is_empty() {
        format!(
            "Status: {} · Priority: {}. Ready to pick up in a focused coding chat.",
            if issue.status.is_empty() { "Open" } else { &issue.status },
            if issue.priority.is_empty() { "Normal" } else { &issue.priority }
        )
    } else {
        truncate_chars(&issue.description.split_whitespace().collect::<Vec<_>>().join(" "), 160)
    };

    let suggested_prompt = format!(
        "Let's work on {} ({}): {}\n\nInspect the relevant files, propose a concise plan, implement the fix, and verify with tests.",
        issue.identifier, issue.title, summary
    );

    let url = if issue.url.trim().is_empty() {
        None
    } else {
        Some(issue.url.clone())
    };

    let context_item = AttachedContextItem {
        id: format!("team:linear:{}", issue.identifier),
        kind: "linear".to_string(),
        ref_id: issue.identifier.clone(),
        title: format!("{} {}", issue.identifier, issue.title),
        subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
        url,
        snippet: format!(
            "{}: {}\nStatus: {} | Priority: {}\n{}",
            issue.identifier, issue.title, issue.status, issue.priority, summary
        ),
        metadata: None,
    };

    NewActionCard {
        id: None,
        kind: "linear".to_string(),
        ref_code: issue.identifier.clone(),
        title: issue.title.clone(),
        summary,
        tags,
        suggested_prompt,
        context_item: Some(context_item),
    }
}

fn short_ref_suffix(raw: &str) -> String {
    let alnum: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase();
    if alnum.len() >= 4 {
        alnum[alnum.len() - 4..].to_string()
    } else if !alnum.is_empty() {
        alnum
    } else {
        Uuid::new_v4().to_string()[..4].to_uppercase()
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let mut out: String = chars[..max.saturating_sub(1)].iter().collect();
        out.push('…');
        out
    }
}

pub fn synthesize_deterministic(
    persona: &TeamPersonaRecord,
    ctx: &RunnerContext,
    user_prompt: Option<&str>,
) -> PersonaOutput {
    let archetype = persona_archetype(persona);

    if let Some(raw_user) = user_prompt {
        let user_text = raw_user.trim();
        let lower = user_text.to_lowercase();

        // Check if user mentioned one of the open Linear issues explicitly
        if let Some(issue) = ctx
            .open_linear_issues
            .iter()
            .find(|i| lower.contains(&i.identifier.to_lowercase()))
        {
            let card = card_from_linear_issue(persona, issue);
            return PersonaOutput {
                text: format!(
                    "Pulled {} (“{}”) from your open Linear queue. I packaged the context into a ready-to-launch card below.",
                    issue.identifier, issue.title
                ),
                action_card: Some(card),
            };
        }

        let asks_for_work = contains_any_word(
            &lower,
            &[
                "next", "suggest", "triage", "linear", "issue", "issues", "backlog", "card",
                "check", "review", "audit", "test", "fix", "investigate", "build", "work",
                "priority", "bug",
            ],
        );

        // If asking for next work / triage and we have an open Linear issue, surface it!
        if asks_for_work {
            if let Some(issue) = pick_best_linear_issue(persona, &ctx.open_linear_issues) {
                let card = card_from_linear_issue(persona, issue);
                let text = match archetype {
                    "qa" => format!(
                        "Based on your note, {} looks like the most important item to verify next from Linear.",
                        issue.identifier
                    ),
                    "eng" => format!(
                        "For that area, {} from your Linear queue stands out as the highest-leverage technical task to tackle next.",
                        issue.identifier
                    ),
                    _ => format!(
                        "Good timing — {} in Linear matches well and is unblocked. Here's a ready-to-start card.",
                        issue.identifier
                    ),
                };
                return PersonaOutput {
                    text,
                    action_card: Some(card),
                };
            }
        }

        let snippet = truncate_chars(user_text, 80);
        let outcome_note = ctx
            .recent_outcomes
            .first()
            .map(|o| format!(" (keeping recent chat “{}” [{}] in mind)", truncate_chars(&o.title, 40), o.status))
            .unwrap_or_default();

        if asks_for_work {
            let (kind, prefix, tag) = match archetype {
                "qa" => ("qa", "QA", "Verification"),
                "eng" => ("pr", "ENG", "Engineering"),
                "pm" => ("chat", "PLAN", "Scoped"),
                _ => ("chat", "TASK", persona.role.as_str()),
            };
            let mut ref_code = format!("{}-{}", prefix, &Uuid::new_v4().to_string()[..4].to_uppercase());
            while ctx.existing_ref_codes.contains(&ref_code) {
                ref_code = format!("{}-{}", prefix, &Uuid::new_v4().to_string()[..4].to_uppercase());
            }
            let title = truncate_chars(user_text, 68);
            let summary = format!(
                "Focused task scoped by {} ({}) from your request{}.",
                persona.name, persona.role, outcome_note
            );
            let suggested_prompt = format!(
                "{}: {}\n\nWork through this step by step, verify changes locally, and summarize the outcome.",
                ref_code, user_text
            );
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.clone(),
                title: title.clone(),
                summary: summary.clone(),
                tags: vec![tag.to_string(), "Requested".to_string()],
                suggested_prompt,
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.clone(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Requested via {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {user_text}"),
                    metadata: None,
                }),
            };
            let text = match archetype {
                "qa" => format!(
                    "On it — I framed a verification pass for “{snippet}”{outcome_note}. Click Start Chat when you want to run it locally."
                ),
                "eng" => format!(
                    "Makes sense — I scoped an engineering follow-up for “{snippet}”{outcome_note}. Launch the card below to dive in."
                ),
                _ => format!(
                    "Got it — I turned “{snippet}” into a scoped action card{outcome_note} so you can kick off a focused local chat."
                ),
            };
            return PersonaOutput {
                text,
                action_card: Some(card),
            };
        }

        let text = match archetype {
            "qa" => format!(
                "Noted on “{snippet}”{outcome_note}. Let me know if you want me to spin up a QA verification card or run a check across recent chats."
            ),
            "eng" => format!(
                "Tracked “{snippet}”{outcome_note}. Mention a Linear ID or ask me to review/fix a specific area whenever you want a ready-to-launch card."
            ),
            _ => format!(
                "Got it — keeping “{snippet}” on my radar{outcome_note}. Ask me what to tackle next or hit Run Check anytime to scan for new work."
            ),
        };
        return PersonaOutput {
            text,
            action_card: None,
        };
    }

    // Proactive check flow:
    // 1. Real open, un-suggested Linear issue
    if let Some(issue) = pick_best_linear_issue(persona, &ctx.open_linear_issues) {
        let card = card_from_linear_issue(persona, issue);
        let text = match archetype {
            "qa" => format!(
                "Scanned Linear and flagged {} (“{}”) — worth a targeted verification pass before it slips.",
                issue.identifier, issue.title
            ),
            "eng" => format!(
                "Checked your open Linear queue and spotted {} (“{}”). Clean technical scope to tackle in a local coding session.",
                issue.identifier, issue.title
            ),
            _ => format!(
                "Linear check complete: {} (“{}”) is open and ready to move forward.",
                issue.identifier, issue.title
            ),
        };
        return PersonaOutput {
            text,
            action_card: Some(card),
        };
    }

    // 2. Recent chat outcomes not yet carded
    for outcome in &ctx.recent_outcomes {
        let suffix = short_ref_suffix(&outcome.chat_id);
        let (kind, ref_code, title, summary, prompt_prefix, tags) = match archetype {
            "qa" => (
                "qa",
                format!("QA-{suffix}"),
                format!("Verify changes from: {}", truncate_chars(&outcome.title, 52)),
                format!(
                    "Chat status is '{}'{}. Run a quick regression, edge-case, and accessibility verification pass.",
                    outcome.status,
                    outcome
                        .project_name
                        .as_deref()
                        .map(|p| format!(" in {p}"))
                        .unwrap_or_default()
                ),
                "Run a focused QA & accessibility verification pass for the recent work in",
                vec!["Regression".to_string(), "QA".to_string()],
            ),
            "eng" => (
                "pr",
                format!("REV-{suffix}"),
                format!("Review & harden: {}", truncate_chars(&outcome.title, 52)),
                format!(
                    "Follow up on '{}' ({}) — review diff quality, error handling, and test coverage.",
                    truncate_chars(&outcome.title, 48),
                    outcome.status
                ),
                "Review the recent changes and harden error handling/tests for",
                vec!["Review".to_string(), "Reliability".to_string()],
            ),
            _ => (
                "chat",
                format!("NEXT-{suffix}"),
                format!("Follow up on: {}", truncate_chars(&outcome.title, 52)),
                format!(
                    "Recent session '{}' is marked '{}'. Capture next steps or unblock remaining follow-ups.",
                    truncate_chars(&outcome.title, 48),
                    outcome.status
                ),
                "Review progress and scope the next concrete step following",
                vec!["Follow-up".to_string(), outcome.status.clone()],
            ),
        };

        if !ctx.existing_ref_codes.contains(&ref_code.to_uppercase()) {
            let suggested_prompt = format!(
                "{} “{}” (chat {}).{}",
                prompt_prefix,
                outcome.title,
                outcome.chat_id,
                outcome
                    .summary
                    .as_deref()
                    .map(|s| format!("\n\nLatest summary: {s}"))
                    .unwrap_or_default()
            );
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.clone(),
                title: title.clone(),
                summary: summary.clone(),
                tags,
                suggested_prompt,
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.clone(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {summary}"),
                    metadata: None,
                }),
            };
            return PersonaOutput {
                text: format!(
                    "Reviewed recent chat outcomes — “{}” ({}) looks ready for a {} follow-up.",
                    truncate_chars(&outcome.title, 48),
                    outcome.status,
                    persona.role
                ),
                action_card: Some(card),
            };
        }
    }

    // 3. Recent local chats not yet carded
    for chat in &ctx.recent_chats {
        let suffix = short_ref_suffix(&chat.id);
        let prefix = match archetype {
            "qa" => "QA",
            "eng" => "REV",
            _ => "CHAT",
        };
        let ref_code = format!("{prefix}-{suffix}");
        if !ctx.existing_ref_codes.contains(&ref_code.to_uppercase()) {
            let kind = match archetype {
                "qa" => "qa",
                "eng" => "pr",
                _ => "chat",
            };
            let title = format!("Follow-up check: {}", truncate_chars(&chat.title, 50));
            let summary = if chat.last_message_preview.trim().is_empty() {
                "Revisit this active local thread to wrap up loose ends or add tests.".to_string()
            } else {
                format!("Latest activity: {}", truncate_chars(&chat.last_message_preview, 120))
            };
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.clone(),
                title: title.clone(),
                summary: summary.clone(),
                tags: vec![persona.role.clone(), "Local Chat".to_string()],
                suggested_prompt: format!(
                    "Follow up on local chat “{}” ({}): verify remaining tasks, clean up edge cases, and run tests.",
                    chat.title, chat.id
                ),
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.clone(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {summary}"),
                    metadata: None,
                }),
            };
            return PersonaOutput {
                text: format!(
                    "Checked your recent local threads — “{}” could use a quick {} pass.",
                    truncate_chars(&chat.title, 48),
                    persona.role
                ),
                action_card: Some(card),
            };
        }
    }

    // 4. Role-appropriate curated backlog ideas (strictly deduplicated by ref_code)
    let curated: Vec<(&str, &str, &str, &str, Vec<&str>, &str)> = match archetype {
        "pm" => vec![
            (
                "linear",
                "PM-101",
                "Triage open backlog & flag quick wins",
                "Connect a Linear API key or review recent local chats to turn loose threads into prioritized deliverables.",
                vec!["Triage", "Quick win"],
                "Help me review my current backlog and recent work to pick the top 3 concrete deliverables for today.",
            ),
            (
                "chat",
                "PM-102",
                "Draft release notes for recent changes",
                "Summarize recent merged commits and completed chats into crisp user-facing release notes.",
                vec!["Docs", "Release"],
                "Inspect git log for the last 20 commits and draft concise, user-facing release notes.",
            ),
        ],
        "eng" => vec![
            (
                "pr",
                "ENG-201",
                "Audit backend error paths & timeouts",
                "Check external HTTP calls and WebSocket handlers for bounded timeouts and clean reconnect recovery.",
                vec!["Reliability", "Backend"],
                "Audit backend HTTP requests and WebSocket lifecycle handlers for missing timeouts or unhandled error paths.",
            ),
            (
                "pr",
                "ENG-202",
                "Verify test coverage on critical API routes",
                "Ensure new endpoints have integration tests covering happy paths, invalid payloads, and auth guards.",
                vec!["Testing", "API"],
                "Review backend API route tests and add missing coverage for edge cases and auth boundaries.",
            ),
        ],
        "qa" => vec![
            (
                "qa",
                "QA-201",
                "Smoke-test keyboard navigation across workspace",
                "Verify Tab order, Escape dismissal, and screen-reader labels across sidebar, composer, and right rail.",
                vec!["A11y", "Keyboard"],
                "Run a keyboard navigation and ARIA semantics pass across the main workspace layout and fix any gaps.",
            ),
            (
                "qa",
                "QA-202",
                "Check offline & reconnect UX resilience",
                "Verify error banners, retry actions, and loading indicators behave cleanly when the backend restarts.",
                vec!["Resilience", "UX"],
                "Verify how the UI handles temporary backend disconnects and ensure retry/error states are clear and accessible.",
            ),
        ],
        _ => vec![(
            "chat",
            "TEAM-101",
            "Run a focused workspace health check",
            "Review recent activity and identify the highest-impact follow-up for this role.",
            vec!["Check-in"],
            "Review recent repository changes and suggest the highest-leverage next step.",
        )],
    };

    for (kind, ref_code, title, summary, tags, suggested_prompt) in curated {
        if !ctx.existing_ref_codes.contains(&ref_code.to_uppercase()) {
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.to_string(),
                title: title.to_string(),
                summary: summary.to_string(),
                tags: tags.into_iter().map(str::to_string).collect(),
                suggested_prompt: suggested_prompt.to_string(),
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.to_string(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {summary}"),
                    metadata: None,
                }),
            };
            return PersonaOutput {
                text: format!(
                    "Finished a quick check — no new Linear items yet, so I queued a high-leverage {} pass below.",
                    persona.role
                ),
                action_card: Some(card),
            };
        }
    }

    // 5. Everything already surfaced — do NOT emit a duplicate card
    PersonaOutput {
        text: format!(
            "Checked your connected sources — everything actionable is already queued in the feed ({} tracked cards, {} recent chat outcomes). No duplicate suggestions added.",
            ctx.existing_ref_codes.len(),
            ctx.recent_outcomes.len()
        ),
        action_card: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_registry::AgentRegistry;

    #[test]
    fn test_is_persona_due_scheduling() {
        let now = Utc::now();
        let mut p = TeamPersonaRecord {
            id: "pm".into(),
            name: "Maya".into(),
            role: "PM".into(),
            initials: "MY".into(),
            accent: "#5e6ad2".into(),
            status: "online".into(),
            system_prompt: String::new(),
            enabled: true,
            schedule_minutes: 30,
            sources: vec!["linear".into()],
            last_run_at: None,
            is_builtin: true,
        };
        assert!(is_persona_due(&p, now));

        p.last_run_at = Some((now - ChronoDuration::minutes(10)).to_rfc3339());
        assert!(!is_persona_due(&p, now));

        p.last_run_at = Some((now - ChronoDuration::minutes(31)).to_rfc3339());
        assert!(is_persona_due(&p, now));

        p.enabled = false;
        assert!(!is_persona_due(&p, now));

        p.enabled = true;
        p.schedule_minutes = 0;
        assert!(!is_persona_due(&p, now));
    }

    #[test]
    fn test_resolve_reply_persona_routing() {
        let db = Database::open_in_memory().unwrap();
        let runner = TeamRunner::new();

        assert_eq!(
            runner.resolve_reply_persona(&db, Some("qa"), "hello").unwrap().id,
            "qa"
        );
        assert_eq!(
            runner.resolve_reply_persona(&db, None, "@eng check ws").unwrap().id,
            "eng"
        );
        assert_eq!(
            runner.resolve_reply_persona(&db, None, "Hey Sora can you test this?").unwrap().id,
            "qa"
        );
        assert_eq!(
            runner.resolve_reply_persona(&db, None, "general status update").unwrap().id,
            "pm"
        );
    }

    #[tokio::test]
    async fn test_proactive_check_deduplicates_cards_and_uses_linear_stub() {
        let db = Database::open_in_memory().unwrap();
        let mut settings = db.get_settings().unwrap();
        settings.linear_api_key = "lin_test_key".into();
        db.save_settings(&settings).unwrap();

        let agents = AgentRegistry::open_in_temp().unwrap();
        let (ext, stub_handle) =
            crate::external_integrations::test_stub::spawn_external_api_stub().await;
        let mut state = AppState::new(db, agents, 0);
        state.external = ext;

        let pm = team_db::get_persona(&state.db, "pm").unwrap().unwrap();

        // Run PM check multiple times: every generated card ref_code must be strictly unique
        for _ in 0..5 {
            state
                .team
                .execute_persona_check(state.clone(), pm.clone(), true)
                .await;
        }

        let msgs = team_db::list_messages(&state.db).unwrap();
        let mut seen_refs = HashSet::new();
        for msg in &msgs {
            if let Some(ref card) = msg.action_card {
                let norm = card.ref_code.to_uppercase();
                assert!(
                    seen_refs.insert(norm.clone()),
                    "duplicate ref_code detected: {norm}"
                );
            }
        }
        // Stub provides at least one real Linear issue (e.g. ENG-101 / ENG-102)
        assert!(
            seen_refs.iter().any(|r| r.starts_with("ENG-") && r != "ENG-142" && r != "ENG-156"),
            "expected proactive check to pull a live Linear issue from stub; got {:?}",
            seen_refs
        );

        // Scheduled check (is_manual = false) when nothing new exists must NOT spam feed
        let count_before_sched = team_db::list_messages(&state.db).unwrap().len();
        state
            .team
            .execute_persona_check(state.clone(), pm.clone(), false)
            .await;
        assert_eq!(
            team_db::list_messages(&state.db).unwrap().len(),
            count_before_sched,
            "scheduled run with no new card should not post a status-only message"
        );

        let updated_pm = team_db::get_persona(&state.db, "pm").unwrap().unwrap();
        assert!(updated_pm.last_run_at.is_some());
        assert_ne!(updated_pm.status, "running");

        stub_handle.abort();
    }

    #[tokio::test]
    async fn test_gather_context_respects_chats_source_opt_out() {
        let db = Database::open_in_memory().unwrap();
        db.create_chat(crate::models::CreateChatReq {
            title: Some("Private Local Secret Chat".into()),
            ..Default::default()
        })
        .unwrap();
        team_db::upsert_chat_outcome(
            &db,
            crate::team::models::UpsertChatOutcomeReq {
                chat_id: "c-priv".into(),
                title: "Private Outcome".into(),
                project_name: None,
                status: "completed".into(),
                summary: Some("secret summary".into()),
                card_id: None,
            },
        )
        .unwrap();

        let agents = AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, 0);

        // Persona with only `linear` source must NOT gather local chats or outcomes
        let mut linear_only = team_db::get_persona(&state.db, "pm").unwrap().unwrap();
        linear_only.sources = vec!["linear".to_string()];
        let ctx = state.team.gather_context(&state, &linear_only).await;
        assert!(ctx.recent_chats.is_empty());
        assert!(ctx.recent_outcomes.is_empty());

        // Persona with `chats` source DOES gather them
        linear_only.sources = vec!["chats".to_string()];
        let ctx2 = state.team.gather_context(&state, &linear_only).await;
        assert_eq!(ctx2.recent_chats.len(), 1);
        assert_eq!(ctx2.recent_outcomes.len(), 1);
    }

    #[test]
    fn test_parse_llm_output_sanitizes_non_http_urls() {
        let p = TeamPersonaRecord {
            id: "pm".into(),
            name: "Maya".into(),
            role: "PM".into(),
            initials: "MY".into(),
            accent: "#5e6ad2".into(),
            status: "online".into(),
            system_prompt: String::new(),
            enabled: true,
            schedule_minutes: 30,
            sources: vec!["linear".into()],
            last_run_at: None,
            is_builtin: true,
        };
        let ctx = RunnerContext {
            recent_outcomes: vec![],
            recent_chats: vec![],
            recent_messages: vec![],
            existing_ref_codes: HashSet::new(),
            open_linear_issues: vec![],
        };
        let raw_bad = r#"{"text":"Check this","action_card":{"kind":"linear","ref_code":"SEC-1","title":"XSS","summary":"test","tags":[],"suggested_prompt":"fix","url":"javascript:alert(1)"}}"#;
        let out_bad = parse_llm_output(raw_bad, &p, &ctx).unwrap();
        assert_eq!(
            out_bad.action_card.unwrap().context_item.unwrap().url,
            None
        );

        let raw_good = r#"{"text":"Check this","action_card":{"kind":"linear","ref_code":"SEC-2","title":"Valid","summary":"test","tags":[],"suggested_prompt":"fix","url":"https://linear.app/team/issue/SEC-2"}}"#;
        let out_good = parse_llm_output(raw_good, &p, &ctx).unwrap();
        assert_eq!(
            out_good
                .action_card
                .unwrap()
                .context_item
                .unwrap()
                .url
                .as_deref(),
            Some("https://linear.app/team/issue/SEC-2")
        );
    }
}
