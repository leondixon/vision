use crate::db::Database;
use crate::models::{AttachedContextItem, ToolCallRecord};
use crate::team::models::{
    default_card_action_type, default_persona_avatar, default_routing_mode, derive_initials,
    is_valid_card_action_type, is_valid_card_status, is_valid_outcome_status,
    is_valid_persona_id, is_valid_persona_runtime, is_valid_persona_status, is_valid_routing_mode,
    normalize_and_validate_cron_expr, normalize_and_validate_event_subscriptions,
    normalize_persona_avatar, CreatePersonaReq, NewActionCard, TeamActionCardRecord,
    TeamChatOutcomeRecord, TeamMessageRecord, TeamPersonaRecord, TeamTriggerRecord, TeamTurnRoute,
    UpdatePersonaReq, UpsertChatOutcomeReq,
};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::HashSet;
use uuid::Uuid;

const MAX_TEAM_MESSAGES: i64 = 200;
const MAX_TRIGGERS_PER_PERSONA: i64 = 200;

const PERSONA_SELECT_COLS: &str = "id, name, role, initials, accent, status, system_prompt, enabled, schedule_minutes, sources_json, last_run_at, is_builtin, runtime, agent_id, model, last_error, avatar, cron_expr, event_subscriptions_json, routing_mode";
const CARD_SELECT_COLS: &str = "id, message_id, kind, ref_code, title, summary, tags_json, suggested_prompt, context_item_json, status, started_chat_id, created_at, updated_at, action_type, action_label, project_id, branch, use_worktree, agent_id, model, url, target_chat_id";
const TRIGGER_SELECT_COLS: &str = "id, persona_id, source, event, payload_json, dedupe_key, status, error, message_id, created_at, started_at, finished_at";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeletePersonaError {
    NotFound,
    IsBuiltin,
    Db(String),
}

fn ensure_team_column(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| format!("pragma table_info({table}): {e}"))?;
    let existing: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    if !existing.iter().any(|c| c == column) {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )
        .map_err(|e| format!("alter table {table} add {column}: {e}"))?;
    }
    Ok(())
}

pub fn init_team_tables(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS team_personas (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            role TEXT NOT NULL,
            initials TEXT NOT NULL,
            accent TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'online',
            system_prompt TEXT NOT NULL DEFAULT '',
            enabled INTEGER NOT NULL DEFAULT 1,
            schedule_minutes INTEGER NOT NULL DEFAULT 0,
            sources_json TEXT NOT NULL DEFAULT '[\"linear\",\"chats\"]',
            last_run_at TEXT,
            is_builtin INTEGER NOT NULL DEFAULT 0,
            sort_order INTEGER NOT NULL DEFAULT 100,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS team_messages (
            id TEXT PRIMARY KEY,
            author_kind TEXT NOT NULL,
            persona_id TEXT,
            text TEXT NOT NULL,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS team_action_cards (
            id TEXT PRIMARY KEY,
            message_id TEXT NOT NULL UNIQUE REFERENCES team_messages(id) ON DELETE CASCADE,
            kind TEXT NOT NULL,
            ref_code TEXT NOT NULL,
            title TEXT NOT NULL,
            summary TEXT NOT NULL,
            tags_json TEXT NOT NULL DEFAULT '[]',
            suggested_prompt TEXT NOT NULL DEFAULT '',
            context_item_json TEXT,
            status TEXT NOT NULL DEFAULT 'pending',
            started_chat_id TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS team_chat_outcomes (
            chat_id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            project_name TEXT,
            status TEXT NOT NULL DEFAULT 'started',
            summary TEXT,
            card_id TEXT,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS team_triggers (
            id TEXT PRIMARY KEY,
            persona_id TEXT NOT NULL,
            source TEXT NOT NULL,
            event TEXT NOT NULL,
            payload_json TEXT,
            dedupe_key TEXT,
            status TEXT NOT NULL DEFAULT 'queued',
            error TEXT,
            message_id TEXT,
            created_at TEXT NOT NULL,
            started_at TEXT,
            finished_at TEXT
        );

        CREATE TABLE IF NOT EXISTS team_linear_issue_state (
            issue_id TEXT PRIMARY KEY,
            identifier TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT '',
            assignee_id TEXT,
            seen_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_team_messages_created
            ON team_messages(created_at);
        CREATE INDEX IF NOT EXISTS idx_team_cards_ref_code
            ON team_action_cards(ref_code);
        CREATE INDEX IF NOT EXISTS idx_team_triggers_persona_created
            ON team_triggers(persona_id, created_at DESC);
        CREATE INDEX IF NOT EXISTS idx_team_triggers_dedupe
            ON team_triggers(persona_id, dedupe_key, status);
        ",
    )
    .map_err(|e| format!("init team tables: {e}"))?;

    // Persona runtime, avatar & error migrations
    ensure_team_column(conn, "team_personas", "runtime", "TEXT NOT NULL DEFAULT 'llm'")?;
    ensure_team_column(conn, "team_personas", "agent_id", "TEXT")?;
    ensure_team_column(conn, "team_personas", "model", "TEXT")?;
    ensure_team_column(conn, "team_personas", "cursor_session_id", "TEXT")?;
    ensure_team_column(conn, "team_personas", "last_error", "TEXT")?;
    ensure_team_column(conn, "team_personas", "avatar", "TEXT")?;
    ensure_team_column(conn, "team_personas", "cron_expr", "TEXT")?;
    ensure_team_column(
        conn,
        "team_personas",
        "event_subscriptions_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_team_column(
        conn,
        "team_personas",
        "routing_mode",
        "TEXT NOT NULL DEFAULT 'auto'",
    )?;

    // Team message trace & routing migrations
    ensure_team_column(
        conn,
        "team_messages",
        "tool_calls_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_team_column(
        conn,
        "team_messages",
        "thoughts_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_team_column(conn, "team_messages", "route_json", "TEXT")?;

    // Rich action card migrations
    ensure_team_column(
        conn,
        "team_action_cards",
        "action_type",
        "TEXT NOT NULL DEFAULT 'start_chat'",
    )?;
    ensure_team_column(conn, "team_action_cards", "action_label", "TEXT")?;
    ensure_team_column(conn, "team_action_cards", "project_id", "TEXT")?;
    ensure_team_column(conn, "team_action_cards", "branch", "TEXT")?;
    ensure_team_column(conn, "team_action_cards", "use_worktree", "INTEGER")?;
    ensure_team_column(conn, "team_action_cards", "agent_id", "TEXT")?;
    ensure_team_column(conn, "team_action_cards", "model", "TEXT")?;
    ensure_team_column(conn, "team_action_cards", "url", "TEXT")?;
    ensure_team_column(conn, "team_action_cards", "target_chat_id", "TEXT")?;

    // Clean up legacy seeded built-in personas and demo starter messages so teams start empty.
    cleanup_legacy_seeded_data(conn)?;

    Ok(())
}

fn cleanup_legacy_seeded_data(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "DELETE FROM team_triggers WHERE persona_id IN (SELECT id FROM team_personas WHERE is_builtin = 1)",
        [],
    )
    .map_err(|e| format!("cleanup legacy builtin triggers: {e}"))?;
    conn.execute("DELETE FROM team_personas WHERE is_builtin = 1", [])
        .map_err(|e| format!("cleanup legacy builtin personas: {e}"))?;
    conn.execute(
        "DELETE FROM team_action_cards WHERE message_id IN ('team-msg-1', 'team-msg-2', 'team-msg-3')",
        [],
    )
    .map_err(|e| format!("cleanup legacy starter cards: {e}"))?;
    conn.execute(
        "DELETE FROM team_messages WHERE id IN ('team-msg-1', 'team-msg-2', 'team-msg-3')",
        [],
    )
    .map_err(|e| format!("cleanup legacy starter messages: {e}"))?;
    // Clean up any orphaned triggers, action cards, and persona messages left behind
    // by removed built-in bots or previously deleted personas.
    conn.execute(
        "DELETE FROM team_triggers WHERE persona_id NOT IN (SELECT id FROM team_personas)",
        [],
    )
    .map_err(|e| format!("cleanup orphaned team triggers: {e}"))?;
    conn.execute(
        "DELETE FROM team_action_cards
         WHERE message_id IN (
             SELECT id FROM team_messages
             WHERE persona_id IS NOT NULL
               AND persona_id NOT IN (SELECT id FROM team_personas)
         )",
        [],
    )
    .map_err(|e| format!("cleanup orphaned team action cards: {e}"))?;
    conn.execute(
        "DELETE FROM team_messages
         WHERE persona_id IS NOT NULL
           AND persona_id NOT IN (SELECT id FROM team_personas)",
        [],
    )
    .map_err(|e| format!("cleanup orphaned team messages: {e}"))?;
    Ok(())
}

fn row_to_persona(r: &rusqlite::Row<'_>) -> rusqlite::Result<TeamPersonaRecord> {
    let sources_json: String = r.get(9)?;
    let sources: Vec<String> = serde_json::from_str(&sources_json).unwrap_or_default();
    let runtime: String = r
        .get::<_, Option<String>>(12)?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "llm".to_string());
    let avatar: Option<String> = r
        .get::<_, Option<String>>(16)?
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let cron_expr: Option<String> = r
        .get::<_, Option<String>>(17)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let event_subscriptions_json: String = r
        .get::<_, Option<String>>(18)?
        .unwrap_or_else(|| "[]".to_string());
    let event_subscriptions: Vec<String> =
        serde_json::from_str(&event_subscriptions_json).unwrap_or_default();
    let routing_mode: String = r
        .get::<_, Option<String>>(19)?
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_valid_routing_mode(s))
        .unwrap_or_else(default_routing_mode);
    Ok(TeamPersonaRecord {
        id: r.get(0)?,
        name: r.get(1)?,
        role: r.get(2)?,
        initials: r.get(3)?,
        accent: r.get(4)?,
        status: r.get(5)?,
        system_prompt: r.get(6)?,
        enabled: r.get::<_, i64>(7)? != 0,
        schedule_minutes: r.get(8)?,
        sources,
        last_run_at: r.get(10)?,
        is_builtin: r.get::<_, i64>(11)? != 0,
        runtime,
        agent_id: r.get(13)?,
        model: r.get(14)?,
        workspace_dir: String::new(),
        avatar,
        last_error: r.get(15)?,
        cron_expr,
        event_subscriptions,
        routing_mode,
    })
}

fn row_to_card(r: &rusqlite::Row<'_>) -> rusqlite::Result<TeamActionCardRecord> {
    let tags_json: String = r.get(6)?;
    let ctx_json: Option<String> = r.get(8)?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
    let context_item: Option<AttachedContextItem> = ctx_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let action_type = r
        .get::<_, Option<String>>(13)?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(default_card_action_type);
    let use_worktree: Option<bool> = r.get::<_, Option<i64>>(17)?.map(|v| v != 0);
    Ok(TeamActionCardRecord {
        id: r.get(0)?,
        message_id: r.get(1)?,
        kind: r.get(2)?,
        ref_code: r.get(3)?,
        title: r.get(4)?,
        summary: r.get(5)?,
        tags,
        suggested_prompt: r.get(7)?,
        context_item,
        status: r.get(9)?,
        started_chat_id: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
        action_type,
        action_label: r.get(14)?,
        project_id: r.get(15)?,
        branch: r.get(16)?,
        use_worktree,
        agent_id: r.get(18)?,
        model: r.get(19)?,
        url: r.get(20)?,
        target_chat_id: r.get(21)?,
    })
}

fn row_to_trigger(r: &rusqlite::Row<'_>) -> rusqlite::Result<TeamTriggerRecord> {
    let payload_json: Option<String> = r.get(4)?;
    let payload: Option<Value> = payload_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    Ok(TeamTriggerRecord {
        id: r.get(0)?,
        persona_id: r.get(1)?,
        source: r.get(2)?,
        event: r.get(3)?,
        payload,
        dedupe_key: r.get(5)?,
        status: r.get(6)?,
        error: r.get(7)?,
        message_id: r.get(8)?,
        created_at: r.get(9)?,
        started_at: r.get(10)?,
        finished_at: r.get(11)?,
    })
}

pub fn list_personas(db: &Database) -> Result<Vec<TeamPersonaRecord>, String> {
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {PERSONA_SELECT_COLS}
                 FROM team_personas
                 ORDER BY sort_order ASC, created_at ASC"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], row_to_persona)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    })
}

pub fn normalize_and_validate_sources(raw: Vec<String>) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for item in raw {
        let norm = item.trim().to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if !matches!(norm.as_str(), "linear" | "chats") {
            return Err(format!(
                "Invalid persona source '{norm}': expected 'linear' or 'chats'"
            ));
        }
        if !out.contains(&norm) {
            out.push(norm);
        }
    }
    Ok(out)
}

fn clean_opt_str(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn get_persona_on_conn(conn: &Connection, id: &str) -> Result<Option<TeamPersonaRecord>, String> {
    conn.query_row(
        &format!("SELECT {PERSONA_SELECT_COLS} FROM team_personas WHERE id = ?1"),
        params![id],
        row_to_persona,
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn get_persona(db: &Database, id: &str) -> Result<Option<TeamPersonaRecord>, String> {
    db.with_conn(|conn| get_persona_on_conn(conn, id))
}

pub fn create_persona(db: &Database, req: CreatePersonaReq) -> Result<TeamPersonaRecord, String> {
    let name = req.name.trim().to_string();
    let role = req.role.trim().to_string();
    if name.is_empty() {
        return Err("Persona name is required".to_string());
    }
    if role.is_empty() {
        return Err("Persona role is required".to_string());
    }

    let runtime = req
        .runtime
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "llm".to_string());
    if !is_valid_persona_runtime(&runtime) {
        return Err(format!(
            "Invalid persona runtime '{runtime}': expected 'llm', 'acp', or 'cursor'"
        ));
    }

    let routing_mode = req
        .routing_mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(default_routing_mode);
    if !is_valid_routing_mode(&routing_mode) {
        return Err(format!(
            "Invalid routing_mode '{routing_mode}': expected 'auto' or 'pinned'"
        ));
    }

    let agent_id = if runtime == "acp" {
        clean_opt_str(req.agent_id)
    } else {
        None
    };
    let model = clean_opt_str(req.model);
    let explicit_avatar = normalize_persona_avatar(req.avatar.as_deref())?;

    let initials = req
        .initials
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(3).collect::<String>().to_uppercase())
        .unwrap_or_else(|| derive_initials(&name));

    let accent = req
        .accent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("#5e6ad2")
        .to_string();

    let enabled = req.enabled.unwrap_or(true);
    let schedule_minutes = req.schedule_minutes.unwrap_or(0).max(0);
    let cron_expr = normalize_and_validate_cron_expr(req.cron_expr.as_deref())?;
    let event_subscriptions =
        normalize_and_validate_event_subscriptions(req.event_subscriptions.unwrap_or_default())?;
    let sources = normalize_and_validate_sources(
        req.sources
            .unwrap_or_else(|| vec!["linear".to_string(), "chats".to_string()]),
    )?;
    let status = if enabled && (schedule_minutes > 0 || cron_expr.is_some()) {
        "online"
    } else {
        "idle"
    }
    .to_string();

    let slug: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(20)
        .collect();
    let short_id = &Uuid::new_v4().to_string()[..6];
    let id = if slug.is_empty() {
        format!("persona-{short_id}")
    } else {
        format!("{slug}-{short_id}")
    };
    if !is_valid_persona_id(&id) {
        return Err(format!("Generated invalid persona id '{id}'"));
    }

    let avatar = Some(
        explicit_avatar.unwrap_or_else(|| default_persona_avatar(&id).to_string()),
    );

    let now = Utc::now().to_rfc3339();
    let sources_json = serde_json::to_string(&sources).unwrap_or_else(|_| "[]".to_string());
    let event_subscriptions_json =
        serde_json::to_string(&event_subscriptions).unwrap_or_else(|_| "[]".to_string());
    let system_prompt = req.system_prompt.trim().to_string();

    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO team_personas
             (id, name, role, initials, accent, status, system_prompt, enabled, schedule_minutes, sources_json, last_run_at, is_builtin, sort_order, created_at, updated_at, runtime, agent_id, model, cursor_session_id, last_error, avatar, cron_expr, event_subscriptions_json, routing_mode)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, 0, 100, ?11, ?11, ?12, ?13, ?14, NULL, NULL, ?15, ?16, ?17, ?18)",
            params![
                id,
                name,
                role,
                initials,
                accent,
                status,
                system_prompt,
                if enabled { 1i64 } else { 0i64 },
                schedule_minutes,
                sources_json,
                now,
                runtime,
                agent_id,
                model,
                avatar,
                cron_expr,
                event_subscriptions_json,
                routing_mode,
            ],
        )
        .map_err(|e| format!("insert team persona: {e}"))?;
        Ok(())
    })?;

    Ok(TeamPersonaRecord {
        id,
        name,
        role,
        initials,
        accent,
        status,
        system_prompt,
        enabled,
        schedule_minutes,
        sources,
        last_run_at: None,
        is_builtin: false,
        runtime,
        agent_id,
        model,
        workspace_dir: String::new(),
        avatar,
        last_error: None,
        cron_expr,
        event_subscriptions,
        routing_mode,
    })
}

pub fn update_persona(
    db: &Database,
    id: &str,
    req: UpdatePersonaReq,
) -> Result<Option<TeamPersonaRecord>, String> {
    if let Some(ref name) = req.name {
        if name.trim().is_empty() {
            return Err("Persona name cannot be empty".to_string());
        }
    }
    if let Some(ref role) = req.role {
        if role.trim().is_empty() {
            return Err("Persona role cannot be empty".to_string());
        }
    }
    let validated_sources = match req.sources {
        Some(s) => Some(normalize_and_validate_sources(s)?),
        None => None,
    };
    let explicit_status = match req.status {
        Some(s) => {
            let trimmed = s.trim();
            if !is_valid_persona_status(trimmed) {
                return Err(format!(
                    "Invalid persona status '{trimmed}': expected online, idle, or running"
                ));
            }
            Some(trimmed.to_string())
        }
        None => None,
    };
    let explicit_runtime = match req.runtime {
        Some(r) => {
            let norm = r.trim().to_ascii_lowercase();
            if !is_valid_persona_runtime(&norm) {
                return Err(format!(
                    "Invalid persona runtime '{norm}': expected 'llm', 'acp', or 'cursor'"
                ));
            }
            Some(norm)
        }
        None => None,
    };
    let explicit_avatar = match req.avatar.as_deref() {
        Some(raw) => Some(normalize_persona_avatar(Some(raw))?),
        None => None,
    };
    let explicit_cron_expr = match req.cron_expr {
        Some(opt) => Some(normalize_and_validate_cron_expr(opt.as_deref())?),
        None => None,
    };
    let validated_event_subscriptions = match req.event_subscriptions {
        Some(subs) => Some(normalize_and_validate_event_subscriptions(subs)?),
        None => None,
    };
    let explicit_routing_mode = match req.routing_mode {
        Some(rm) => {
            let norm = rm.trim().to_ascii_lowercase();
            if !is_valid_routing_mode(&norm) {
                return Err(format!(
                    "Invalid routing_mode '{norm}': expected 'auto' or 'pinned'"
                ));
            }
            Some(norm)
        }
        None => None,
    };

    let now = Utc::now().to_rfc3339();

    db.with_conn(|conn| {
        let Some(mut cur) = get_persona_on_conn(conn, id)? else {
            return Ok(None);
        };

        let prev_runtime = cur.runtime.clone();

        if let Some(name) = req.name {
            cur.name = name.trim().to_string();
        }
        if let Some(role) = req.role {
            cur.role = role.trim().to_string();
        }
        if let Some(initials) = req.initials {
            let trimmed = initials.trim();
            if trimmed.is_empty() {
                cur.initials = derive_initials(&cur.name);
            } else {
                cur.initials = trimmed.chars().take(3).collect::<String>().to_uppercase();
            }
        }
        if let Some(accent) = req.accent {
            let trimmed = accent.trim();
            if !trimmed.is_empty() {
                cur.accent = trimmed.to_string();
            }
        }
        if let Some(avatar_opt) = explicit_avatar {
            cur.avatar = avatar_opt;
        }
        if let Some(prompt) = req.system_prompt {
            cur.system_prompt = prompt.trim().to_string();
        }
        if let Some(schedule) = req.schedule_minutes {
            cur.schedule_minutes = schedule.max(0);
        }
        if let Some(sources) = validated_sources {
            cur.sources = sources;
        }
        if let Some(runtime) = explicit_runtime {
            cur.runtime = runtime;
        }
        if let Some(agent_opt) = req.agent_id {
            cur.agent_id = clean_opt_str(agent_opt);
        }
        if cur.runtime != "acp" {
            cur.agent_id = None;
        }
        if let Some(model_opt) = req.model {
            cur.model = clean_opt_str(model_opt);
        }
        if let Some(cron_opt) = explicit_cron_expr {
            cur.cron_expr = cron_opt;
        }
        if let Some(subs) = validated_event_subscriptions {
            cur.event_subscriptions = subs;
        }
        if let Some(routing_mode) = explicit_routing_mode {
            cur.routing_mode = routing_mode;
        }

        let runtime_changed = prev_runtime != cur.runtime;

        // Only mutate `status` when explicitly requested or when `enabled` changes
        // (and never overwrite an active "running" status on an unrelated PATCH).
        let mut update_status = false;
        if let Some(enabled) = req.enabled {
            cur.enabled = enabled;
            if cur.status != "running" {
                cur.status = if enabled && (cur.schedule_minutes > 0 || cur.cron_expr.is_some()) {
                    "online".to_string()
                } else {
                    "idle".to_string()
                };
                update_status = true;
            }
        }
        if let Some(status) = explicit_status {
            cur.status = status;
            update_status = true;
        }

        let sources_json = serde_json::to_string(&cur.sources).unwrap_or_else(|_| "[]".to_string());
        let event_subscriptions_json =
            serde_json::to_string(&cur.event_subscriptions).unwrap_or_else(|_| "[]".to_string());

        if update_status {
            conn.execute(
                "UPDATE team_personas
                 SET name = ?2, role = ?3, initials = ?4, accent = ?5, status = ?6,
                     system_prompt = ?7, enabled = ?8, schedule_minutes = ?9, sources_json = ?10,
                     runtime = ?11, agent_id = ?12, model = ?13,
                     cursor_session_id = CASE WHEN ?14 = 1 THEN NULL ELSE cursor_session_id END,
                     avatar = ?15, cron_expr = ?16, event_subscriptions_json = ?17,
                     routing_mode = ?18, updated_at = ?19
                 WHERE id = ?1",
                params![
                    cur.id,
                    cur.name,
                    cur.role,
                    cur.initials,
                    cur.accent,
                    cur.status,
                    cur.system_prompt,
                    if cur.enabled { 1i64 } else { 0i64 },
                    cur.schedule_minutes,
                    sources_json,
                    cur.runtime,
                    cur.agent_id,
                    cur.model,
                    if runtime_changed { 1i64 } else { 0i64 },
                    cur.avatar,
                    cur.cron_expr,
                    event_subscriptions_json,
                    cur.routing_mode,
                    now,
                ],
            )
            .map_err(|e| format!("update team persona: {e}"))?;
        } else {
            conn.execute(
                "UPDATE team_personas
                 SET name = ?2, role = ?3, initials = ?4, accent = ?5,
                     system_prompt = ?6, enabled = ?7, schedule_minutes = ?8, sources_json = ?9,
                     runtime = ?10, agent_id = ?11, model = ?12,
                     cursor_session_id = CASE WHEN ?13 = 1 THEN NULL ELSE cursor_session_id END,
                     avatar = ?14, cron_expr = ?15, event_subscriptions_json = ?16,
                     routing_mode = ?17, updated_at = ?18
                 WHERE id = ?1",
                params![
                    cur.id,
                    cur.name,
                    cur.role,
                    cur.initials,
                    cur.accent,
                    cur.system_prompt,
                    if cur.enabled { 1i64 } else { 0i64 },
                    cur.schedule_minutes,
                    sources_json,
                    cur.runtime,
                    cur.agent_id,
                    cur.model,
                    if runtime_changed { 1i64 } else { 0i64 },
                    cur.avatar,
                    cur.cron_expr,
                    event_subscriptions_json,
                    cur.routing_mode,
                    now,
                ],
            )
            .map_err(|e| format!("update team persona: {e}"))?;
        }

        get_persona_on_conn(conn, id)
    })
}

pub fn get_cursor_session_id(db: &Database, id: &str) -> Result<Option<String>, String> {
    db.with_conn(|conn| {
        conn.query_row(
            "SELECT cursor_session_id FROM team_personas WHERE id = ?1",
            params![id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(|opt| opt.flatten())
        .map_err(|e| e.to_string())
    })
}

pub fn set_cursor_session_id(
    db: &Database,
    id: &str,
    session_id: Option<&str>,
) -> Result<(), String> {
    let now = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE team_personas SET cursor_session_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, session_id, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })
}

pub fn update_persona_run_state(
    db: &Database,
    id: &str,
    status: &str,
    last_run_at: Option<&str>,
) -> Result<Option<TeamPersonaRecord>, String> {
    if !is_valid_persona_status(status) {
        return Err(format!("Invalid persona status '{status}'"));
    }
    let now = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        if let Some(run_at) = last_run_at {
            conn.execute(
                "UPDATE team_personas SET status = ?2, last_run_at = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, status, run_at, now],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE team_personas SET status = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, status, now],
            )
            .map_err(|e| e.to_string())?;
        }
        get_persona_on_conn(conn, id)
    })
}

/// Atomically computes the post-run persona status from the current DB row
/// (respecting any mid-run enable/disable or schedule updates) and records `last_run_at`
/// and `last_error` (`None` clears any prior error).
pub fn finish_persona_run_state_with_error(
    db: &Database,
    id: &str,
    finished_at: &str,
    last_error: Option<&str>,
) -> Result<Option<TeamPersonaRecord>, String> {
    let now = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let Some(cur) = get_persona_on_conn(conn, id)? else {
            return Ok(None);
        };
        let next_status = if cur.enabled && (cur.schedule_minutes > 0 || cur.cron_expr.is_some()) {
            "online"
        } else {
            "idle"
        };
        conn.execute(
            "UPDATE team_personas SET status = ?2, last_run_at = ?3, last_error = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, next_status, finished_at, last_error, now],
        )
        .map_err(|e| e.to_string())?;
        get_persona_on_conn(conn, id)
    })
}

pub fn finish_persona_run_state(
    db: &Database,
    id: &str,
    finished_at: &str,
) -> Result<Option<TeamPersonaRecord>, String> {
    finish_persona_run_state_with_error(db, id, finished_at, None)
}

pub fn delete_persona(db: &Database, id: &str) -> Result<(), DeletePersonaError> {
    let existing = get_persona(db, id).map_err(DeletePersonaError::Db)?;
    let Some(persona) = existing else {
        return Err(DeletePersonaError::NotFound);
    };
    if persona.is_builtin {
        return Err(DeletePersonaError::IsBuiltin);
    }
    db.with_conn(|conn| {
        conn.execute("DELETE FROM team_triggers WHERE persona_id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM team_action_cards WHERE message_id IN (SELECT id FROM team_messages WHERE persona_id = ?1)",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM team_messages WHERE persona_id = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM team_personas WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .map_err(DeletePersonaError::Db)?;
    Ok(())
}

pub fn list_messages(db: &Database) -> Result<Vec<TeamMessageRecord>, String> {
    db.with_conn(|conn| {
        let mut msg_stmt = conn
            .prepare(
                "SELECT id, author_kind, persona_id, text, created_at, tool_calls_json, thoughts_json, route_json
                 FROM (
                     SELECT id, author_kind, persona_id, text, created_at, tool_calls_json, thoughts_json, route_json, rowid AS rid
                     FROM team_messages
                     ORDER BY created_at DESC, rowid DESC
                     LIMIT ?1
                 )
                 ORDER BY created_at ASC, rid ASC",
            )
            .map_err(|e| e.to_string())?;

        #[allow(clippy::type_complexity)]
        let raw_msgs: Vec<(
            String,
            String,
            Option<String>,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        )> = msg_stmt
            .query_map(params![MAX_TEAM_MESSAGES], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut card_stmt = conn
            .prepare(&format!(
                "SELECT {CARD_SELECT_COLS}
                 FROM team_action_cards
                 WHERE message_id IN (
                     SELECT id FROM team_messages ORDER BY created_at DESC, rowid DESC LIMIT ?1
                 )"
            ))
            .map_err(|e| e.to_string())?;

        let mut cards_by_msg = std::collections::HashMap::new();
        let card_rows = card_stmt
            .query_map(params![MAX_TEAM_MESSAGES], row_to_card)
            .map_err(|e| e.to_string())?;
        for c in card_rows {
            let card = c.map_err(|e| e.to_string())?;
            cards_by_msg.insert(card.message_id.clone(), card);
        }

        let messages = raw_msgs
            .into_iter()
            .map(
                |(
                    id,
                    author_kind,
                    persona_id,
                    text,
                    created_at,
                    tool_calls_json,
                    thoughts_json,
                    route_json,
                )| {
                    let action_card = cards_by_msg.remove(&id);
                    let tool_calls: Vec<ToolCallRecord> = tool_calls_json
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or_default();
                    let thoughts: Vec<String> = thoughts_json
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or_default();
                    let route: Option<TeamTurnRoute> = route_json
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok());
                    TeamMessageRecord {
                        id,
                        author_kind,
                        persona_id,
                        text,
                        created_at,
                        action_card,
                        tool_calls,
                        thoughts,
                        route,
                    }
                },
            )
            .collect();

        Ok(messages)
    })
}

pub fn create_message(
    db: &Database,
    author_kind: &str,
    persona_id: Option<&str>,
    text: &str,
    card: Option<NewActionCard>,
) -> Result<TeamMessageRecord, String> {
    create_message_full(
        db,
        author_kind,
        persona_id,
        text,
        card,
        Vec::new(),
        Vec::new(),
        None,
    )
}

pub fn create_message_with_trace(
    db: &Database,
    author_kind: &str,
    persona_id: Option<&str>,
    text: &str,
    card: Option<NewActionCard>,
    tool_calls: Vec<ToolCallRecord>,
    thoughts: Vec<String>,
) -> Result<TeamMessageRecord, String> {
    create_message_full(
        db,
        author_kind,
        persona_id,
        text,
        card,
        tool_calls,
        thoughts,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn create_message_full(
    db: &Database,
    author_kind: &str,
    persona_id: Option<&str>,
    text: &str,
    card: Option<NewActionCard>,
    tool_calls: Vec<ToolCallRecord>,
    thoughts: Vec<String>,
    route: Option<TeamTurnRoute>,
) -> Result<TeamMessageRecord, String> {
    let now = Utc::now().to_rfc3339();
    let msg_id = format!("team-msg-{}", Uuid::new_v4());
    let tool_calls_json = serde_json::to_string(&tool_calls).unwrap_or_else(|_| "[]".to_string());
    let thoughts_json = serde_json::to_string(&thoughts).unwrap_or_else(|_| "[]".to_string());
    let route_json = route.as_ref().and_then(|r| serde_json::to_string(r).ok());

    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO team_messages (id, author_kind, persona_id, text, created_at, tool_calls_json, thoughts_json, route_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                msg_id,
                author_kind,
                persona_id,
                text,
                now,
                tool_calls_json,
                thoughts_json,
                route_json
            ],
        )
        .map_err(|e| format!("insert team message: {e}"))?;

        let action_card = if let Some(c) = card {
            let card_id = c.id.unwrap_or_else(|| format!("card-{}", Uuid::new_v4()));
            let tags_json = serde_json::to_string(&c.tags).unwrap_or_else(|_| "[]".to_string());
            let ctx_json = c
                .context_item
                .as_ref()
                .and_then(|ci| serde_json::to_string(ci).ok());
            let action_type = if is_valid_card_action_type(&c.action_type) {
                c.action_type
            } else {
                default_card_action_type()
            };
            let use_worktree_int = c.use_worktree.map(|b| if b { 1i64 } else { 0i64 });

            conn.execute(
                "INSERT INTO team_action_cards
                 (id, message_id, kind, ref_code, title, summary, tags_json, suggested_prompt, context_item_json, status, started_chat_id, created_at, updated_at, action_type, action_label, project_id, branch, use_worktree, agent_id, model, url, target_chat_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'pending', NULL, ?10, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                params![
                    card_id,
                    msg_id,
                    c.kind,
                    c.ref_code,
                    c.title,
                    c.summary,
                    tags_json,
                    c.suggested_prompt,
                    ctx_json,
                    now,
                    action_type,
                    c.action_label,
                    c.project_id,
                    c.branch,
                    use_worktree_int,
                    c.agent_id,
                    c.model,
                    c.url,
                    c.target_chat_id,
                ],
            )
            .map_err(|e| format!("insert team action card: {e}"))?;

            Some(TeamActionCardRecord {
                id: card_id,
                message_id: msg_id.clone(),
                kind: c.kind,
                ref_code: c.ref_code,
                title: c.title,
                summary: c.summary,
                tags: c.tags,
                suggested_prompt: c.suggested_prompt,
                context_item: c.context_item,
                status: "pending".to_string(),
                started_chat_id: None,
                action_type,
                action_label: c.action_label,
                project_id: c.project_id,
                branch: c.branch,
                use_worktree: c.use_worktree,
                agent_id: c.agent_id,
                model: c.model,
                url: c.url,
                target_chat_id: c.target_chat_id,
                created_at: now.clone(),
                updated_at: now.clone(),
            })
        } else {
            None
        };

        Ok(TeamMessageRecord {
            id: msg_id,
            author_kind: author_kind.to_string(),
            persona_id: persona_id.map(str::to_string),
            text: text.to_string(),
            created_at: now,
            action_card,
            tool_calls,
            thoughts,
            route,
        })
    })
}

pub fn get_card(db: &Database, card_id: &str) -> Result<Option<TeamActionCardRecord>, String> {
    db.with_conn(|conn| {
        conn.query_row(
            &format!("SELECT {CARD_SELECT_COLS} FROM team_action_cards WHERE id = ?1"),
            params![card_id],
            row_to_card,
        )
        .optional()
        .map_err(|e| e.to_string())
    })
}

pub fn find_card_id_by_ref_code(db: &Database, ref_code: &str) -> Result<Option<String>, String> {
    let norm = ref_code.trim().to_uppercase();
    if norm.is_empty() {
        return Ok(None);
    }
    db.with_conn(|conn| {
        conn.query_row(
            "SELECT id FROM team_action_cards WHERE UPPER(TRIM(ref_code)) = ?1 LIMIT 1",
            params![norm],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| e.to_string())
    })
}

pub fn get_card_owner_persona_id(db: &Database, card_id: &str) -> Result<Option<String>, String> {
    db.with_conn(|conn| {
        conn.query_row(
            "SELECT m.persona_id
             FROM team_action_cards c
             JOIN team_messages m ON m.id = c.message_id
             WHERE c.id = ?1",
            params![card_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(|opt| opt.flatten())
        .map_err(|e| e.to_string())
    })
}

pub fn update_card_status_returning_prev(
    db: &Database,
    card_id: &str,
    status: &str,
    started_chat_id: Option<String>,
) -> Result<Option<(TeamActionCardRecord, String)>, String> {
    let status = status.trim();
    if !is_valid_card_status(status) {
        return Err(format!(
            "Invalid card status '{status}': expected pending, started, dismissed, or approved"
        ));
    }
    let now = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let Some(existing) = conn
            .query_row(
                &format!("SELECT {CARD_SELECT_COLS} FROM team_action_cards WHERE id = ?1"),
                params![card_id],
                row_to_card,
            )
            .optional()
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };

        let prev_status = existing.status.clone();
        let next_started_chat_id = match status {
            "started" => started_chat_id.or(existing.started_chat_id),
            "pending" => started_chat_id,
            _ => existing.started_chat_id,
        };

        conn.execute(
            "UPDATE team_action_cards
             SET status = ?2, started_chat_id = ?3, updated_at = ?4
             WHERE id = ?1",
            params![card_id, status, next_started_chat_id, now],
        )
        .map_err(|e| format!("update team card status: {e}"))?;

        let updated = conn
            .query_row(
                &format!("SELECT {CARD_SELECT_COLS} FROM team_action_cards WHERE id = ?1"),
                params![card_id],
                row_to_card,
            )
            .optional()
            .map_err(|e| e.to_string())?;

        Ok(updated.map(|c| (c, prev_status)))
    })
}

pub fn update_card_status(
    db: &Database,
    card_id: &str,
    status: &str,
    started_chat_id: Option<String>,
) -> Result<Option<TeamActionCardRecord>, String> {
    Ok(update_card_status_returning_prev(db, card_id, status, started_chat_id)?
        .map(|(card, _)| card))
}

pub fn list_existing_card_ref_codes(db: &Database) -> Result<HashSet<String>, String> {
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare("SELECT ref_code FROM team_action_cards")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut set = HashSet::new();
        for r in rows {
            if let Ok(code) = r {
                set.insert(code.trim().to_uppercase());
            }
        }
        Ok(set)
    })
}

pub fn list_chat_outcomes(db: &Database) -> Result<Vec<TeamChatOutcomeRecord>, String> {
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT chat_id, title, project_name, status, summary, card_id, updated_at
                 FROM team_chat_outcomes
                 ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TeamChatOutcomeRecord {
                    chat_id: r.get(0)?,
                    title: r.get(1)?,
                    project_name: r.get(2)?,
                    status: r.get(3)?,
                    summary: r.get(4)?,
                    card_id: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    })
}

pub fn upsert_chat_outcome(
    db: &Database,
    req: UpsertChatOutcomeReq,
) -> Result<(TeamChatOutcomeRecord, Option<TeamActionCardRecord>), String> {
    let chat_id = req.chat_id.trim().to_string();
    if chat_id.is_empty() {
        return Err("chat_id is required".to_string());
    }
    let status = req.status.trim().to_string();
    if !is_valid_outcome_status(&status) {
        return Err(format!(
            "Invalid chat outcome status '{status}': expected started, active, completed, or blocked"
        ));
    }
    let title = if req.title.trim().is_empty() {
        "Untitled Chat".to_string()
    } else {
        req.title.trim().to_string()
    };
    let project_name = req
        .project_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let summary = req
        .summary
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let card_id = req
        .card_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let now = Utc::now().to_rfc3339();

    db.with_conn(|conn| {
        let existing: Option<(Option<String>, Option<String>)> = conn
            .query_row(
                "SELECT project_name, card_id FROM team_chat_outcomes WHERE chat_id = ?1",
                params![chat_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let effective_project = project_name
            .clone()
            .or_else(|| existing.as_ref().and_then(|e| e.0.clone()));
        let effective_card = card_id
            .clone()
            .or_else(|| existing.as_ref().and_then(|e| e.1.clone()));

        conn.execute(
            "INSERT INTO team_chat_outcomes (chat_id, title, project_name, status, summary, card_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(chat_id) DO UPDATE SET
               title = excluded.title,
               project_name = excluded.project_name,
               status = excluded.status,
               summary = COALESCE(excluded.summary, team_chat_outcomes.summary),
               card_id = COALESCE(excluded.card_id, team_chat_outcomes.card_id),
               updated_at = excluded.updated_at",
            params![
                chat_id,
                title,
                effective_project,
                status,
                summary,
                effective_card,
                now,
            ],
        )
        .map_err(|e| format!("upsert team chat outcome: {e}"))?;

        let record = conn
            .query_row(
                "SELECT chat_id, title, project_name, status, summary, card_id, updated_at
                 FROM team_chat_outcomes WHERE chat_id = ?1",
                params![chat_id],
                |r| {
                    Ok(TeamChatOutcomeRecord {
                        chat_id: r.get(0)?,
                        title: r.get(1)?,
                        project_name: r.get(2)?,
                        status: r.get(3)?,
                        summary: r.get(4)?,
                        card_id: r.get(5)?,
                        updated_at: r.get(6)?,
                    })
                },
            )
            .map_err(|e| e.to_string())?;

        Ok(record)
    })
    .and_then(|record| {
        let updated_card = if status == "started" {
            if let Some(ref cid) = card_id {
                update_card_status(db, cid, "started", Some(record.chat_id.clone()))?
            } else {
                None
            }
        } else {
            None
        };
        Ok((record, updated_card))
    })
}

pub fn reset_messages_and_seed(db: &Database) -> Result<(), String> {
    db.with_conn(|conn| {
        conn.execute("DELETE FROM team_action_cards", [])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM team_messages", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    })
}

// ============================================================================
// Team Triggers & Boot Reconciliation
// ============================================================================

/// Reconciles in-flight trigger rows and running persona statuses left behind by a previous
/// backend process. Must be called synchronously at boot before accepting triggers so
/// stale `queued`/`running` rows never permanently block `dedupe_key`s.
pub fn reconcile_stale_state_on_boot(db: &Database) -> Result<(usize, usize), String> {
    let now = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let failed_triggers = conn
            .execute(
                "UPDATE team_triggers
                 SET status = 'failed',
                     error = 'Interrupted by backend restart',
                     finished_at = COALESCE(finished_at, ?1)
                 WHERE status IN ('queued', 'running')",
                params![now],
            )
            .map_err(|e| format!("reconcile stale team triggers: {e}"))?;

        let reset_personas = conn
            .execute(
                "UPDATE team_personas
                 SET status = CASE WHEN enabled != 0 AND (schedule_minutes > 0 OR (cron_expr IS NOT NULL AND TRIM(cron_expr) != '')) THEN 'online' ELSE 'idle' END,
                     updated_at = ?1
                 WHERE status = 'running'",
                params![now],
            )
            .map_err(|e| format!("reconcile stale running personas: {e}"))?;

        Ok((failed_triggers, reset_personas))
    })
}

/// Atomically checks for an active (`queued` or `running`) trigger with the same `dedupe_key`
/// and inserts `trigger` (plus retains newest 200 per persona) if none exists.
/// Returns `Ok(Some(existing))` if deduped, or `Ok(None)` if `trigger` was inserted.
pub fn insert_trigger_if_not_deduped(
    db: &Database,
    trigger: &TeamTriggerRecord,
) -> Result<Option<TeamTriggerRecord>, String> {
    let payload_json = trigger
        .payload
        .as_ref()
        .and_then(|v| serde_json::to_string(v).ok());

    db.with_conn(|conn| {
        if let Some(ref key) = trigger.dedupe_key {
            let existing = conn
                .query_row(
                    &format!(
                        "SELECT {TRIGGER_SELECT_COLS}
                         FROM team_triggers
                         WHERE persona_id = ?1 AND dedupe_key = ?2 AND status IN ('queued', 'running')
                         ORDER BY created_at DESC, rowid DESC
                         LIMIT 1"
                    ),
                    params![trigger.persona_id, key],
                    row_to_trigger,
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(dup) = existing {
                return Ok(Some(dup));
            }
        }

        conn.execute(
            "INSERT INTO team_triggers
             (id, persona_id, source, event, payload_json, dedupe_key, status, error, message_id, created_at, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                trigger.id,
                trigger.persona_id,
                trigger.source,
                trigger.event,
                payload_json,
                trigger.dedupe_key,
                trigger.status,
                trigger.error,
                trigger.message_id,
                trigger.created_at,
                trigger.started_at,
                trigger.finished_at,
            ],
        )
        .map_err(|e| format!("insert team trigger: {e}"))?;

        // Retain only the newest 200 triggers per persona.
        conn.execute(
            "DELETE FROM team_triggers
             WHERE persona_id = ?1
               AND id NOT IN (
                   SELECT id FROM team_triggers
                   WHERE persona_id = ?1
                   ORDER BY created_at DESC, rowid DESC
                   LIMIT ?2
               )",
            params![trigger.persona_id, MAX_TRIGGERS_PER_PERSONA],
        )
        .map_err(|e| format!("prune team triggers: {e}"))?;

        Ok(None)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinearIssueSnapshot {
    pub issue_id: String,
    pub identifier: String,
    pub updated_at: String,
    pub status: String,
    pub assignee_id: Option<String>,
}

pub fn list_linear_issue_snapshots(
    db: &Database,
) -> Result<std::collections::HashMap<String, LinearIssueSnapshot>, String> {
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT issue_id, identifier, updated_at, status, assignee_id
                 FROM team_linear_issue_state",
            )
            .map_err(|e| format!("prepare list linear snapshots: {e}"))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(LinearIssueSnapshot {
                    issue_id: r.get(0)?,
                    identifier: r.get(1)?,
                    updated_at: r.get(2)?,
                    status: r.get(3)?,
                    assignee_id: r.get(4)?,
                })
            })
            .map_err(|e| format!("query linear snapshots: {e}"))?;
        let mut map = std::collections::HashMap::new();
        for row in rows {
            let snap = row.map_err(|e| format!("read linear snapshot: {e}"))?;
            map.insert(snap.issue_id.clone(), snap);
        }
        Ok(map)
    })
}

pub fn upsert_linear_issue_snapshots(
    db: &Database,
    snapshots: &[LinearIssueSnapshot],
) -> Result<(), String> {
    if snapshots.is_empty() {
        return Ok(());
    }
    let now = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "INSERT INTO team_linear_issue_state (issue_id, identifier, updated_at, status, assignee_id, seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(issue_id) DO UPDATE SET
                    identifier = excluded.identifier,
                    updated_at = excluded.updated_at,
                    status = excluded.status,
                    assignee_id = excluded.assignee_id,
                    seen_at = excluded.seen_at",
            )
            .map_err(|e| format!("prepare upsert linear snapshot: {e}"))?;
        for snap in snapshots {
            stmt.execute(params![
                snap.issue_id,
                snap.identifier,
                snap.updated_at,
                snap.status,
                snap.assignee_id,
                now,
            ])
            .map_err(|e| format!("upsert linear snapshot: {e}"))?;
        }
        Ok(())
    })
}

#[cfg(test)]
pub fn insert_trigger(db: &Database, trigger: &TeamTriggerRecord) -> Result<(), String> {
    let mut t = trigger.clone();
    t.dedupe_key = None;
    let _ = insert_trigger_if_not_deduped(db, &t)?;
    Ok(())
}

pub fn update_trigger_status(
    db: &Database,
    trigger_id: &str,
    status: &str,
    started_at: Option<&str>,
    finished_at: Option<&str>,
    error: Option<&str>,
    message_id: Option<&str>,
) -> Result<Option<TeamTriggerRecord>, String> {
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE team_triggers
             SET status = ?2,
                 started_at = COALESCE(?3, started_at),
                 finished_at = COALESCE(?4, finished_at),
                 error = ?5,
                 message_id = COALESCE(?6, message_id)
             WHERE id = ?1",
            params![trigger_id, status, started_at, finished_at, error, message_id],
        )
        .map_err(|e| format!("update team trigger: {e}"))?;

        conn.query_row(
            &format!("SELECT {TRIGGER_SELECT_COLS} FROM team_triggers WHERE id = ?1"),
            params![trigger_id],
            row_to_trigger,
        )
        .optional()
        .map_err(|e| e.to_string())
    })
}

pub fn set_trigger_message_id(
    db: &Database,
    trigger_id: &str,
    persona_id: &str,
    message_id: &str,
) -> Result<(), String> {
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE team_triggers SET message_id = ?3 WHERE id = ?1 AND persona_id = ?2",
            params![trigger_id, persona_id, message_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })
}

pub fn list_triggers(
    db: &Database,
    persona_id: &str,
    limit: usize,
) -> Result<Vec<TeamTriggerRecord>, String> {
    let clamped = (limit as i64).clamp(1, MAX_TRIGGERS_PER_PERSONA);
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {TRIGGER_SELECT_COLS}
                 FROM team_triggers
                 WHERE persona_id = ?1
                 ORDER BY created_at DESC, rowid DESC
                 LIMIT ?2"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![persona_id, clamped], row_to_trigger)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn test_fresh_db_starts_empty_and_persona_crud() {
        let db = Database::open_in_memory().unwrap();
        assert!(list_personas(&db).unwrap().is_empty());
        assert!(list_messages(&db).unwrap().is_empty());

        // Re-running init_team_tables keeps fresh DB empty
        db.with_conn(|c| init_team_tables(c)).unwrap();
        assert!(list_personas(&db).unwrap().is_empty());
        assert!(list_messages(&db).unwrap().is_empty());

        assert_eq!(
            delete_persona(&db, "nope"),
            Err(DeletePersonaError::NotFound)
        );

        // Create, update, delete custom persona
        let created = create_persona(
            &db,
            CreatePersonaReq {
                name: "Alex Mercer".into(),
                role: "Security".into(),
                initials: None,
                accent: None,
                avatar: None,
                system_prompt: "Watch for auth regressions".into(),
                enabled: Some(true),
                schedule_minutes: Some(45),
                sources: Some(vec!["chats".into()]),
                runtime: Some("cursor".into()),
                agent_id: None,
                model: Some("grok".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.initials, "AM");
        assert!(!created.is_builtin);
        assert_eq!(created.schedule_minutes, 45);
        assert_eq!(created.runtime, "cursor");
        assert_eq!(created.model.as_deref(), Some("grok"));

        // Persist cursor_session_id, then change runtime -> clears cursor_session_id
        set_cursor_session_id(&db, &created.id, Some("cur-sess-1")).unwrap();
        assert_eq!(
            get_cursor_session_id(&db, &created.id).unwrap().as_deref(),
            Some("cur-sess-1")
        );

        let updated = update_persona(
            &db,
            &created.id,
            UpdatePersonaReq {
                role: Some("SecOps".into()),
                enabled: Some(false),
                runtime: Some("llm".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(updated.role, "SecOps");
        assert!(!updated.enabled);
        assert_eq!(updated.status, "idle");
        assert_eq!(updated.runtime, "llm");
        assert_eq!(get_cursor_session_id(&db, &created.id).unwrap(), None);

        delete_persona(&db, &created.id).unwrap();
        assert!(get_persona(&db, &created.id).unwrap().is_none());
    }

    #[test]
    fn test_chat_outcomes_and_card_status_linkage() {
        let db = Database::open_in_memory().unwrap();
        let persona = create_persona(
            &db,
            CreatePersonaReq {
                name: "Triage Bot".into(),
                role: "PM".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let msg = create_message(
            &db,
            "persona",
            Some(&persona.id),
            "Take a look at this task",
            Some(NewActionCard {
                kind: "linear".into(),
                ref_code: "ENG-142".into(),
                title: "ENG-142 Shortcut".into(),
                summary: "Add shortcut".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let card_id = msg.action_card.unwrap().id;

        let (outcome, linked_card) = upsert_chat_outcome(
            &db,
            UpsertChatOutcomeReq {
                chat_id: "chat-abc".into(),
                title: "ENG-142 Shortcut".into(),
                project_name: Some("Clankers".into()),
                status: "started".into(),
                summary: None,
                card_id: Some(card_id.clone()),
            },
        )
        .unwrap();

        assert_eq!(outcome.chat_id, "chat-abc");
        assert_eq!(outcome.status, "started");
        let card = linked_card.expect("linked card should be updated");
        assert_eq!(card.status, "started");
        assert_eq!(card.started_chat_id.as_deref(), Some("chat-abc"));

        // Updating outcome to completed preserves project_name and card_id
        let (completed, _) = upsert_chat_outcome(
            &db,
            UpsertChatOutcomeReq {
                chat_id: "chat-abc".into(),
                title: "ENG-142 Shortcut".into(),
                project_name: None,
                status: "completed".into(),
                summary: Some("Implemented Cmd+Shift+U with tests".into()),
                card_id: None,
            },
        )
        .unwrap();
        assert_eq!(completed.status, "completed");
        assert_eq!(completed.project_name.as_deref(), Some("Clankers"));
        assert_eq!(completed.card_id.as_deref(), Some(card_id.as_str()));
        assert_eq!(
            completed.summary.as_deref(),
            Some("Implemented Cmd+Shift+U with tests")
        );

        // Reset clears all cards and messages without re-seeding demo items
        create_message(&db, "user", None, "hello team", None).unwrap();
        assert_eq!(list_messages(&db).unwrap().len(), 2);
        reset_messages_and_seed(&db).unwrap();
        assert!(list_messages(&db).unwrap().is_empty());
    }

    #[test]
    fn test_sources_validation_and_mid_run_status_race() {
        let db = Database::open_in_memory().unwrap();
        let pm = create_persona(
            &db,
            CreatePersonaReq {
                name: "Planner".into(),
                role: "PM".into(),
                schedule_minutes: Some(30),
                ..Default::default()
            },
        )
        .unwrap();

        // Reject unknown source on create and update
        assert!(create_persona(
            &db,
            CreatePersonaReq {
                name: "Bad Source".into(),
                role: "Ops".into(),
                initials: None,
                accent: None,
                system_prompt: String::new(),
                enabled: None,
                schedule_minutes: None,
                sources: Some(vec!["linear".into(), "slack_unknown".into()]),
                ..Default::default()
            },
        )
        .is_err());

        assert!(update_persona(
            &db,
            &pm.id,
            UpdatePersonaReq {
                sources: Some(vec!["invalid".into()]),
                ..Default::default()
            },
        )
        .is_err());

        // Simulate persona entering "running", then user disables mid-run & edits name
        update_persona_run_state(&db, &pm.id, "running", None).unwrap();
        let mid_patch = update_persona(
            &db,
            &pm.id,
            UpdatePersonaReq {
                name: Some("Planner Updated".into()),
                enabled: Some(false),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(mid_patch.name, "Planner Updated");
        assert!(!mid_patch.enabled);
        assert_eq!(mid_patch.status, "running");

        // When the run completes, finish_persona_run_state derives "idle" from the current DB row
        let finished = finish_persona_run_state(&db, &pm.id, "2026-12-14T22:00:00Z")
            .unwrap()
            .unwrap();
        assert_eq!(finished.status, "idle");
        assert_eq!(
            finished.last_run_at.as_deref(),
            Some("2026-12-14T22:00:00Z")
        );
    }

    #[test]
    fn test_rich_action_card_persistence_and_trigger_retention() {
        let db = Database::open_in_memory().unwrap();
        let msg = create_message(
            &db,
            "persona",
            Some("pm"),
            "Please approve deploy",
            Some(NewActionCard {
                kind: "pr".into(),
                ref_code: "DEPLOY-42".into(),
                title: "Approve production deploy".into(),
                summary: "All tests green".into(),
                tags: vec!["deploy".into()],
                suggested_prompt: "Deploy v1.2".into(),
                action_type: "confirm".into(),
                action_label: Some("Approve Deploy".into()),
                project_id: Some("proj-1".into()),
                branch: Some("main".into()),
                use_worktree: Some(true),
                agent_id: Some("claude".into()),
                model: Some("sonnet".into()),
                url: Some("https://example.com/pr/42".into()),
                target_chat_id: Some("chat-target-9".into()),
                ..Default::default()
            }),
        )
        .unwrap();

        let card = msg.action_card.unwrap();
        assert_eq!(card.action_type, "confirm");
        assert_eq!(card.action_label.as_deref(), Some("Approve Deploy"));
        assert_eq!(card.project_id.as_deref(), Some("proj-1"));
        assert_eq!(card.branch.as_deref(), Some("main"));
        assert_eq!(card.use_worktree, Some(true));
        assert_eq!(card.agent_id.as_deref(), Some("claude"));
        assert_eq!(card.model.as_deref(), Some("sonnet"));
        assert_eq!(card.url.as_deref(), Some("https://example.com/pr/42"));
        assert_eq!(card.target_chat_id.as_deref(), Some("chat-target-9"));

        // Serializes target_chat_id as "chat_id"
        let json = serde_json::to_value(&card).unwrap();
        assert_eq!(json["chat_id"], "chat-target-9");
        assert!(json.get("target_chat_id").is_none());

        // Case-insensitive ref_code lookup and owner persona lookup
        assert_eq!(
            find_card_id_by_ref_code(&db, "deploy-42").unwrap().as_deref(),
            Some(card.id.as_str())
        );
        assert_eq!(
            get_card_owner_persona_id(&db, &card.id).unwrap().as_deref(),
            Some("pm")
        );

        // Approve card status
        let approved = update_card_status(&db, &card.id, "approved", None)
            .unwrap()
            .unwrap();
        assert_eq!(approved.status, "approved");

        // Insert 205 triggers for pm -> only 200 kept
        let base_time = Utc::now() - Duration::seconds(500);
        for i in 0..205 {
            let trig = TeamTriggerRecord {
                id: format!("trg_{i:04}"),
                persona_id: "pm".into(),
                source: "webhook".into(),
                event: format!("event {i}"),
                payload: Some(serde_json::json!({ "idx": i })),
                dedupe_key: Some(format!("dk-{i}")),
                status: "done".into(),
                error: None,
                message_id: None,
                created_at: (base_time + Duration::seconds(i)).to_rfc3339(),
                started_at: None,
                finished_at: None,
            };
            insert_trigger(&db, &trig).unwrap();
        }
        let listed = list_triggers(&db, "pm", 250).unwrap();
        assert_eq!(listed.len(), 200);
        assert_eq!(listed[0].id, "trg_0204");
        assert_eq!(listed[199].id, "trg_0005");
    }

    #[test]
    fn test_legacy_seeded_personas_and_messages_removed_on_migration() {
        let conn = Connection::open_in_memory().unwrap();
        // Simulate an older database with seeded builtin personas and starter messages
        conn.execute_batch(
            "
            CREATE TABLE team_personas (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                role TEXT NOT NULL,
                initials TEXT NOT NULL,
                accent TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'online',
                system_prompt TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                schedule_minutes INTEGER NOT NULL DEFAULT 0,
                sources_json TEXT NOT NULL DEFAULT '[\"linear\",\"chats\"]',
                last_run_at TEXT,
                is_builtin INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER NOT NULL DEFAULT 100,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE team_messages (
                id TEXT PRIMARY KEY,
                author_kind TEXT NOT NULL,
                persona_id TEXT,
                text TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            INSERT INTO team_personas (id, name, role, initials, accent, status, system_prompt, enabled, schedule_minutes, sources_json, is_builtin, sort_order, created_at, updated_at)
            VALUES
                ('pm', 'Maya', 'PM', 'MY', '#5e6ad2', 'online', 'PM prompt', 1, 30, '[\"linear\"]', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('eng', 'Devon', 'Tech Lead', 'DV', '#3fb950', 'online', 'Eng prompt', 1, 60, '[\"linear\"]', 1, 2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('qa', 'Sora', 'QA', 'SR', '#f59e0b', 'idle', 'QA prompt', 1, 0, '[\"linear\"]', 1, 3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('legacy-custom', 'Legacy Bot', 'Ops', 'LB', '#888888', 'idle', '', 1, 0, '[\"chats\"]', 0, 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            INSERT INTO team_messages (id, author_kind, persona_id, text, created_at)
            VALUES
                ('team-msg-1', 'persona', 'pm', 'Seeded message', '2026-01-01T00:00:00Z'),
                ('pm-real-msg', 'persona', 'pm', 'Real check from removed builtin', '2026-01-01T01:00:00Z'),
                ('orphan-msg', 'persona', 'deleted-bot', 'Leftover from deleted bot', '2026-01-01T02:00:00Z'),
                ('legacy-custom-msg', 'persona', 'legacy-custom', 'Custom bot message', '2026-01-01T03:00:00Z'),
                ('custom-msg-1', 'user', NULL, 'User message', '2026-01-02T00:00:00Z');
            CREATE TABLE team_action_cards (
                id TEXT PRIMARY KEY,
                message_id TEXT NOT NULL UNIQUE REFERENCES team_messages(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                ref_code TEXT NOT NULL,
                title TEXT NOT NULL,
                summary TEXT NOT NULL,
                tags_json TEXT NOT NULL DEFAULT '[]',
                suggested_prompt TEXT NOT NULL DEFAULT '',
                context_item_json TEXT,
                status TEXT NOT NULL DEFAULT 'pending',
                started_chat_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            INSERT INTO team_action_cards (id, message_id, kind, ref_code, title, summary, status, created_at, updated_at)
            VALUES
                ('card-pm', 'pm-real-msg', 'linear', 'ENG-1', 'PM card', 'Summary', 'pending', '2026-01-01T01:00:00Z', '2026-01-01T01:00:00Z'),
                ('card-orphan', 'orphan-msg', 'linear', 'ENG-2', 'Orphan card', 'Summary', 'pending', '2026-01-01T02:00:00Z', '2026-01-01T02:00:00Z'),
                ('card-custom', 'legacy-custom-msg', 'linear', 'ENG-3', 'Custom card', 'Summary', 'pending', '2026-01-01T03:00:00Z', '2026-01-01T03:00:00Z');
            ",
        )
        .unwrap();

        init_team_tables(&conn).unwrap();

        // Legacy seeded builtins and starter messages are deleted
        assert!(get_persona_on_conn(&conn, "pm").unwrap().is_none());
        assert!(get_persona_on_conn(&conn, "eng").unwrap().is_none());
        assert!(get_persona_on_conn(&conn, "qa").unwrap().is_none());
        // User-created custom persona, its message/card, and user messages are preserved
        assert_eq!(
            get_persona_on_conn(&conn, "legacy-custom").unwrap().unwrap().avatar,
            None
        );
        let msg_ids: Vec<String> = conn
            .prepare("SELECT id FROM team_messages ORDER BY created_at ASC")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            msg_ids,
            vec!["legacy-custom-msg".to_string(), "custom-msg-1".to_string()]
        );
        let card_ids: Vec<String> = conn
            .prepare("SELECT id FROM team_action_cards ORDER BY created_at ASC")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(card_ids, vec!["card-custom".to_string()]);
    }

    #[test]
    fn test_delete_persona_removes_messages_and_action_cards() {
        let db = Database::open_in_memory().unwrap();
        let doomed = create_persona(
            &db,
            CreatePersonaReq {
                name: "Doomed Bot".into(),
                role: "Ops".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let keeper = create_persona(
            &db,
            CreatePersonaReq {
                name: "Keeper Bot".into(),
                role: "QA".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let doomed_msg = create_message(
            &db,
            "persona",
            Some(&doomed.id),
            "Suggestion from doomed bot",
            Some(NewActionCard {
                kind: "linear".into(),
                ref_code: "OPS-1".into(),
                title: "Doomed card".into(),
                summary: "Should be removed".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let keeper_msg = create_message(
            &db,
            "persona",
            Some(&keeper.id),
            "Suggestion from keeper bot",
            Some(NewActionCard {
                kind: "linear".into(),
                ref_code: "QA-1".into(),
                title: "Keeper card".into(),
                summary: "Should remain".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let user_msg = create_message(&db, "user", None, "Hello bots", None).unwrap();

        delete_persona(&db, &doomed.id).unwrap();

        let remaining_msgs = list_messages(&db).unwrap();
        let remaining_ids: Vec<&str> = remaining_msgs.iter().map(|m| m.id.as_str()).collect();
        assert!(!remaining_ids.contains(&doomed_msg.id.as_str()));
        assert!(remaining_ids.contains(&keeper_msg.id.as_str()));
        assert!(remaining_ids.contains(&user_msg.id.as_str()));

        let doomed_card_id = doomed_msg.action_card.unwrap().id;
        let keeper_card_id = keeper_msg.action_card.unwrap().id;
        assert!(get_card(&db, &doomed_card_id).unwrap().is_none());
        assert!(get_card(&db, &keeper_card_id).unwrap().is_some());
    }

    #[test]
    fn test_persona_avatar_crud_and_validation() {
        use crate::team::models::{is_valid_persona_avatar, VALID_PERSONA_AVATARS};

        let db = Database::open_in_memory().unwrap();
        assert!(list_personas(&db).unwrap().is_empty());

        // Explicit avatar (trimmed & case-normalized)
        let explicit = create_persona(
            &db,
            CreatePersonaReq {
                name: "Heavy Unit".into(),
                role: "Infra".into(),
                avatar: Some("  Forge  ".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(explicit.avatar.as_deref(), Some("forge"));
        assert_eq!(
            get_persona(&db, &explicit.id).unwrap().unwrap().avatar.as_deref(),
            Some("forge")
        );

        // Omitted avatar -> deterministic default from the 8 canonical IDs
        let auto_default = create_persona(
            &db,
            CreatePersonaReq {
                name: "Scout Unit".into(),
                role: "Recon".into(),
                avatar: None,
                ..Default::default()
            },
        )
        .unwrap();
        let assigned = auto_default
            .avatar
            .as_deref()
            .expect("custom persona should get a default avatar");
        assert!(is_valid_persona_avatar(assigned));
        assert_eq!(assigned, default_persona_avatar(&auto_default.id));
        assert!(VALID_PERSONA_AVATARS.contains(&assigned));

        // Empty string avatar on create -> deterministic default assigned
        let blank_default = create_persona(
            &db,
            CreatePersonaReq {
                name: "Blank Avatar".into(),
                role: "Support".into(),
                avatar: Some("   ".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            blank_default.avatar.as_deref(),
            Some(default_persona_avatar(&blank_default.id))
        );

        // Reject unknown avatar on create
        assert!(create_persona(
            &db,
            CreatePersonaReq {
                name: "Unknown Bot".into(),
                role: "Ops".into(),
                avatar: Some("r2d2".into()),
                ..Default::default()
            },
        )
        .is_err());

        // Update avatar without status change (else SQL branch)
        let updated = update_persona(
            &db,
            &explicit.id,
            UpdatePersonaReq {
                avatar: Some("Spectre".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(updated.avatar.as_deref(), Some("spectre"));

        // Update avatar WITH status/enabled change (if update_status SQL branch)
        let updated_with_status = update_persona(
            &db,
            &explicit.id,
            UpdatePersonaReq {
                avatar: Some("astro".into()),
                enabled: Some(false),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(updated_with_status.avatar.as_deref(), Some("astro"));
        assert!(!updated_with_status.enabled);

        // Omitting avatar on update preserves existing avatar
        let preserved = update_persona(
            &db,
            &explicit.id,
            UpdatePersonaReq {
                role: Some("Platform".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(preserved.avatar.as_deref(), Some("astro"));

        // Reject unknown avatar on update and preserve existing value
        assert!(update_persona(
            &db,
            &explicit.id,
            UpdatePersonaReq {
                avatar: Some("unknown-droid".into()),
                ..Default::default()
            },
        )
        .is_err());
        assert_eq!(
            get_persona(&db, &explicit.id).unwrap().unwrap().avatar.as_deref(),
            Some("astro")
        );

        // Empty string on update clears avatar cleanly to None
        let cleared = update_persona(
            &db,
            &explicit.id,
            UpdatePersonaReq {
                avatar: Some("".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(cleared.avatar, None);
    }

    #[test]
    fn test_message_trace_persistence_and_idempotent_migrations() {
        let db = Database::open_in_memory().unwrap();
        let persona = create_persona(
            &db,
            CreatePersonaReq {
                name: "Trace Bot".into(),
                role: "Ops".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let tc = ToolCallRecord {
            id: "tc-1".into(),
            title: "Run clankers linear list".into(),
            kind: "bash".into(),
            status: "completed".into(),
            input: Some(serde_json::json!({ "cmd": "clankers linear list" })),
            output: Some(serde_json::json!({ "count": 3 })),
            diff: None,
        };
        let created = create_message_with_trace(
            &db,
            "persona",
            Some(&persona.id),
            "Checked Linear backlog.",
            None,
            vec![tc.clone()],
            vec!["Checking open issues first".into(), "Summarizing top 3".into()],
        )
        .unwrap();
        assert_eq!(created.tool_calls.len(), 1);
        assert_eq!(created.tool_calls[0].id, "tc-1");
        assert_eq!(created.thoughts.len(), 2);

        // Plain create_message delegates with empty trace
        let plain = create_message(&db, "user", Some(&persona.id), "Thanks!", None).unwrap();
        assert!(plain.tool_calls.is_empty());
        assert!(plain.thoughts.is_empty());

        // Hydrated from SQLite via list_messages
        let listed = list_messages(&db).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].tool_calls.len(), 1);
        assert_eq!(listed[0].tool_calls[0].title, "Run clankers linear list");
        assert_eq!(listed[0].tool_calls[0].status, "completed");
        assert_eq!(
            listed[0].thoughts,
            vec![
                "Checking open issues first".to_string(),
                "Summarizing top 3".to_string()
            ]
        );
        assert_eq!(listed[1].persona_id.as_deref(), Some(persona.id.as_str()));
        assert!(listed[1].tool_calls.is_empty());
        assert!(listed[1].thoughts.is_empty());

        // Idempotent migration on legacy DB missing new columns
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE team_personas (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                role TEXT NOT NULL,
                initials TEXT NOT NULL,
                accent TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'online',
                system_prompt TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                schedule_minutes INTEGER NOT NULL DEFAULT 0,
                sources_json TEXT NOT NULL DEFAULT '[\"linear\",\"chats\"]',
                last_run_at TEXT,
                is_builtin INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER NOT NULL DEFAULT 100,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE team_messages (
                id TEXT PRIMARY KEY,
                author_kind TEXT NOT NULL,
                persona_id TEXT,
                text TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            INSERT INTO team_personas (id, name, role, initials, accent, status, system_prompt, enabled, schedule_minutes, sources_json, is_builtin, sort_order, created_at, updated_at)
            VALUES ('legacy-1', 'Legacy', 'Ops', 'LG', '#5e6ad2', 'idle', '', 1, 0, '[]', 0, 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            INSERT INTO team_messages (id, author_kind, persona_id, text, created_at)
            VALUES ('legacy-msg-1', 'persona', 'legacy-1', 'Old reply', '2026-01-01T00:00:00Z');
            ",
        )
        .unwrap();

        init_team_tables(&conn).unwrap();
        // Second call must remain idempotent
        init_team_tables(&conn).unwrap();

        let p = get_persona_on_conn(&conn, "legacy-1").unwrap().unwrap();
        assert_eq!(p.cron_expr, None);
        assert!(p.event_subscriptions.is_empty());
        let (tc_json, th_json): (String, String) = conn
            .query_row(
                "SELECT tool_calls_json, thoughts_json FROM team_messages WHERE id = 'legacy-msg-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(tc_json, "[]");
        assert_eq!(th_json, "[]");
    }

    #[test]
    fn test_persona_cron_and_event_subscriptions_crud() {
        let db = Database::open_in_memory().unwrap();

        // Reject invalid cron_expr and event_subscriptions on create
        assert!(create_persona(
            &db,
            CreatePersonaReq {
                name: "Bad Cron".into(),
                role: "Ops".into(),
                cron_expr: Some("0 9 * *".into()), // only 4 fields
                ..Default::default()
            },
        )
        .is_err());
        assert!(create_persona(
            &db,
            CreatePersonaReq {
                name: "Bad Cron Chars".into(),
                role: "Ops".into(),
                cron_expr: Some("0 9 * * MON".into()),
                ..Default::default()
            },
        )
        .is_err());
        assert!(create_persona(
            &db,
            CreatePersonaReq {
                name: "Bad Event".into(),
                role: "Ops".into(),
                event_subscriptions: Some(vec!["slack.message".into()]),
                ..Default::default()
            },
        )
        .is_err());

        // Create with valid cron_expr + normalized/deduped event_subscriptions
        let created = create_persona(
            &db,
            CreatePersonaReq {
                name: "Morning Brief".into(),
                role: "PM".into(),
                schedule_minutes: Some(0),
                cron_expr: Some("  0  9  *  *  1-5 ".into()),
                event_subscriptions: Some(vec![
                    "Linear.Issue".into(),
                    "grok_bot.reply".into(),
                    "linear.issue".into(),
                ]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.cron_expr.as_deref(), Some("0 9 * * 1-5"));
        assert_eq!(
            created.event_subscriptions,
            vec!["linear.issue".to_string(), "grok_bot.reply".to_string()]
        );
        assert_eq!(created.status, "online");

        // Omitting cron_expr & event_subscriptions preserves them
        let preserved = update_persona(
            &db,
            &created.id,
            UpdatePersonaReq {
                role: Some("Chief of Staff".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(preserved.cron_expr.as_deref(), Some("0 9 * * 1-5"));
        assert_eq!(
            preserved.event_subscriptions,
            vec!["linear.issue".to_string(), "grok_bot.reply".to_string()]
        );

        // Update cron_expr and event_subscriptions (non-status branch)
        let updated = update_persona(
            &db,
            &created.id,
            UpdatePersonaReq {
                cron_expr: Some(Some("*/15 * * * *".into())),
                event_subscriptions: Some(vec!["chat.completed".into()]),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(updated.cron_expr.as_deref(), Some("*/15 * * * *"));
        assert_eq!(updated.event_subscriptions, vec!["chat.completed".to_string()]);

        // Clear cron_expr with Some(None) + toggle enabled (status branch)
        let cleared = update_persona(
            &db,
            &created.id,
            UpdatePersonaReq {
                cron_expr: Some(None),
                event_subscriptions: Some(vec![]),
                enabled: Some(true),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(cleared.cron_expr, None);
        assert!(cleared.event_subscriptions.is_empty());
        assert_eq!(cleared.status, "idle");

        // Reject invalid cron_expr and event_subscriptions on update
        assert!(update_persona(
            &db,
            &created.id,
            UpdatePersonaReq {
                cron_expr: Some(Some("invalid".into())),
                ..Default::default()
            },
        )
        .is_err());
        assert!(update_persona(
            &db,
            &created.id,
            UpdatePersonaReq {
                event_subscriptions: Some(vec!["not.valid".into()]),
                ..Default::default()
            },
        )
        .is_err());
    }

    #[test]
    fn test_routing_mode_crud_and_route_json_migration_persistence() {
        let db = Database::open_in_memory().unwrap();

        // Reject invalid routing_mode on create
        assert!(create_persona(
            &db,
            CreatePersonaReq {
                name: "Bad Router".into(),
                role: "Ops".into(),
                routing_mode: Some("turbo".into()),
                ..Default::default()
            },
        )
        .is_err());

        // Default routing_mode is "auto"
        let auto_bot = create_persona(
            &db,
            CreatePersonaReq {
                name: "Auto Bot".into(),
                role: "Ops".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(auto_bot.routing_mode, "auto");
        assert_eq!(
            get_persona(&db, &auto_bot.id).unwrap().unwrap().routing_mode,
            "auto"
        );

        // Explicit routing_mode trimmed + lowercased
        let pinned_bot = create_persona(
            &db,
            CreatePersonaReq {
                name: "Pinned Bot".into(),
                role: "Eng".into(),
                routing_mode: Some("  Pinned  ".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(pinned_bot.routing_mode, "pinned");
        assert_eq!(
            list_personas(&db)
                .unwrap()
                .iter()
                .find(|p| p.id == pinned_bot.id)
                .unwrap()
                .routing_mode,
            "pinned"
        );

        // Update routing_mode without status change (else SQL branch)
        let switched = update_persona(
            &db,
            &pinned_bot.id,
            UpdatePersonaReq {
                routing_mode: Some("auto".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(switched.routing_mode, "auto");

        // Update routing_mode WITH status/enabled change (if update_status SQL branch)
        let repinned = update_persona(
            &db,
            &pinned_bot.id,
            UpdatePersonaReq {
                routing_mode: Some("pinned".into()),
                enabled: Some(false),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(repinned.routing_mode, "pinned");
        assert!(!repinned.enabled);

        // Omitting routing_mode preserves existing value
        let preserved = update_persona(
            &db,
            &pinned_bot.id,
            UpdatePersonaReq {
                role: Some("Staff Eng".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(preserved.routing_mode, "pinned");

        // Reject invalid routing_mode on update
        assert!(update_persona(
            &db,
            &pinned_bot.id,
            UpdatePersonaReq {
                routing_mode: Some("manual".into()),
                ..Default::default()
            },
        )
        .is_err());

        // Persist & hydrate TeamTurnRoute via create_message_full
        let route = TeamTurnRoute {
            intent: "deep_reasoning".into(),
            agent_id: Some("claude".into()),
            model: Some("opus".into()),
            reason: "Architecture trade-off analysis".into(),
            source: "llm".into(),
        };
        let routed_msg = create_message_full(
            &db,
            "persona",
            Some(&auto_bot.id),
            "Here is the architecture breakdown.",
            None,
            Vec::new(),
            vec!["Comparing approaches".into()],
            Some(route.clone()),
        )
        .unwrap();
        assert_eq!(routed_msg.route.as_ref(), Some(&route));

        let plain_msg = create_message(&db, "user", Some(&auto_bot.id), "Thanks!", None).unwrap();
        assert_eq!(plain_msg.route, None);

        let listed = list_messages(&db).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].route.as_ref(), Some(&route));
        assert_eq!(listed[1].route, None);

        // Idempotent migration on legacy DB missing routing_mode and route_json
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE team_personas (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                role TEXT NOT NULL,
                initials TEXT NOT NULL,
                accent TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'online',
                system_prompt TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                schedule_minutes INTEGER NOT NULL DEFAULT 0,
                sources_json TEXT NOT NULL DEFAULT '[\"linear\",\"chats\"]',
                last_run_at TEXT,
                is_builtin INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER NOT NULL DEFAULT 100,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE team_messages (
                id TEXT PRIMARY KEY,
                author_kind TEXT NOT NULL,
                persona_id TEXT,
                text TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            INSERT INTO team_personas (id, name, role, initials, accent, status, system_prompt, enabled, schedule_minutes, sources_json, is_builtin, sort_order, created_at, updated_at)
            VALUES ('legacy-router-1', 'Legacy', 'Ops', 'LG', '#5e6ad2', 'idle', '', 1, 0, '[]', 0, 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            INSERT INTO team_messages (id, author_kind, persona_id, text, created_at)
            VALUES ('legacy-router-msg-1', 'persona', 'legacy-router-1', 'Old reply', '2026-01-01T00:00:00Z');
            ",
        )
        .unwrap();

        init_team_tables(&conn).unwrap();
        init_team_tables(&conn).unwrap();

        let p = get_persona_on_conn(&conn, "legacy-router-1")
            .unwrap()
            .unwrap();
        assert_eq!(p.routing_mode, "auto");
        let route_json: Option<String> = conn
            .query_row(
                "SELECT route_json FROM team_messages WHERE id = 'legacy-router-msg-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(route_json, None);
    }
}
