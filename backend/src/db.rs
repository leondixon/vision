use crate::feedback::{
    extract_workflow_goal_assessment, normalize_category, normalize_lesson_key, normalize_polarity,
    BotLesson, CreateLessonReq, EvalRegressionItem, EvalSummaryResponse, UpdateLessonReq,
    BOT_LESSONS_SCHEMA_SQL,
};
use crate::models::*;
use crate::orchestrator;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const ENC_PREFIX: &str = "enc:v1:";

fn load_or_create_secret_key(data_dir: &Path) -> Result<[u8; 32], String> {
    let key_path = data_dir.join(".secret_key");
    if key_path.exists() {
        let bytes = fs::read(&key_path).map_err(|e| format!("read .secret_key: {e}"))?;
        if bytes.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Ok(key);
        }
        return Err(format!(
            "Invalid .secret_key length ({} bytes, expected 32)",
            bytes.len()
        ));
    }

    let rng = SystemRandom::new();
    let mut key = [0u8; 32];
    rng.fill(&mut key)
        .map_err(|_| "Failed to generate random encryption key".to_string())?;

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&key_path)
            .map_err(|e| format!("create .secret_key: {e}"))?;
        f.write_all(&key)
            .map_err(|e| format!("write .secret_key: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        fs::write(&key_path, &key).map_err(|e| format!("write .secret_key: {e}"))?;
    }

    Ok(key)
}

pub(crate) fn encrypt_secret(key: &[u8; 32], plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() || plaintext.starts_with(ENC_PREFIX) {
        return Ok(plaintext.to_string());
    }
    let unbound = UnboundKey::new(&AES_256_GCM, key)
        .map_err(|_| "Failed to initialize AES-256-GCM key".to_string())?;
    let sealing_key = LessSafeKey::new(unbound);

    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "Failed to generate nonce".to_string())?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.as_bytes().to_vec();
    sealing_key
        .seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| "Failed to encrypt secret".to_string())?;

    let mut combined = Vec::with_capacity(12 + in_out.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&in_out);

    Ok(format!("{}{}", ENC_PREFIX, STANDARD.encode(&combined)))
}

pub(crate) fn decrypt_secret(key: &[u8; 32], stored: &str) -> Result<String, String> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    let Some(b64) = stored.strip_prefix(ENC_PREFIX) else {
        // Backwards-compatible with existing plaintext rows
        return Ok(stored.to_string());
    };
    let combined = STANDARD
        .decode(b64)
        .map_err(|e| format!("Failed to decode encrypted secret: {e}"))?;
    if combined.len() < 12 + 16 {
        return Err("Encrypted secret is too short".to_string());
    }
    let (nonce_slice, cipher_slice) = combined.split_at(12);
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(nonce_slice);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let unbound = UnboundKey::new(&AES_256_GCM, key)
        .map_err(|_| "Failed to initialize AES-256-GCM key".to_string())?;
    let opening_key = LessSafeKey::new(unbound);

    let mut in_out = cipher_slice.to_vec();
    let plain = opening_key
        .open_in_place(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| "Failed to decrypt secret".to_string())?;
    String::from_utf8(plain.to_vec())
        .map_err(|e| format!("Decrypted secret is not valid UTF-8: {e}"))
}

pub(crate) fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn extract_snippet(content: &str, query: &str, max_chars: usize) -> String {
    let single_line: String = content
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let chars: Vec<char> = single_line.chars().collect();
    if chars.len() <= max_chars {
        return single_line;
    }

    let q_lower = query.trim().to_lowercase();
    let match_char_idx = if q_lower.is_empty() {
        0
    } else {
        let lower_chars: Vec<char> = single_line.to_lowercase().chars().collect();
        let q_chars: Vec<char> = q_lower.chars().collect();
        lower_chars
            .windows(q_chars.len())
            .position(|w| w == q_chars.as_slice())
            .unwrap_or(0)
            .min(chars.len())
    };

    let half = max_chars / 2;
    let start = match_char_idx.saturating_sub(half);
    let end = (start + max_chars).min(chars.len());
    let adjusted_start = end.saturating_sub(max_chars);

    let mut out = String::new();
    if adjusted_start > 0 {
        out.push('…');
    }
    for ch in &chars[adjusted_start..end] {
        out.push(*ch);
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

fn ensure_columns(conn: &Connection, table: &str, cols_to_add: &[(&str, &str)]) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({})", table))
        .map_err(|e| format!("pragma table_info({table}): {e}"))?;
    let existing: std::collections::HashSet<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    for &(col, def) in cols_to_add {
        if !existing.contains(col) {
            conn.execute(
                &format!("ALTER TABLE {} ADD COLUMN {} {}", table, col, def),
                [],
            )
            .map_err(|e| format!("alter table {table} add {col}: {e}"))?;
        }
    }
    Ok(())
}

#[inline]
fn parse_json_vec<T: serde::de::DeserializeOwned>(raw: &str) -> Vec<T> {
    if raw.is_empty() || raw == "[]" {
        return Vec::new();
    }
    serde_json::from_str(raw).unwrap_or_default()
}

const THREAD_SELECT_PREFIX: &str = "SELECT t.id, t.title, t.slug, t.topic, t.status, t.created_by_bot_id, t.origin_message_id,
        t.pinned, t.unread_count, t.last_message_preview, t.last_message_at, t.created_at, t.updated_at,
        t.parent_thread_id, t.parent_message_id,
        (SELECT COUNT(*) FROM threads c WHERE c.parent_thread_id = t.id AND c.decision_id IS NULL) AS side_thread_count,
        (SELECT COUNT(*) FROM thread_messages m WHERE m.thread_id = t.id AND m.sender_type != 'system') AS message_count,
        t.decision_id,
        CASE WHEN t.parent_thread_id IS NULL
             THEN (SELECT COUNT(*) FROM thread_decisions d WHERE d.thread_id = t.id)
             ELSE (SELECT COUNT(*) FROM thread_decisions d WHERE d.side_thread_id = t.id)
        END AS decision_count,
        CASE WHEN t.parent_thread_id IS NULL
             THEN (SELECT COUNT(*) FROM thread_decisions d WHERE d.thread_id = t.id AND d.status = 'open')
             ELSE (SELECT COUNT(*) FROM thread_decisions d WHERE d.side_thread_id = t.id AND d.status = 'open')
        END AS open_decision_count,
        t.execution_mode, t.acp_working_dir, t.workflow_json, t.worktree_branch, t.worktree_base_repo,
        t.linear_issue_id, t.linear_issue_identifier, t.linear_issue_url, t.linear_team_id, t.linear_project_id
 FROM threads t";

pub fn compute_cloud_usage_summary(
    sessions: &[CloudUsageSession],
    now: DateTime<Utc>,
    budget_usd: f64,
    current_hourly_rate_usd: f64,
) -> CloudUsageSummary {
    let month_start = Utc
        .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .single()
        .unwrap_or(now);

    let mut total_secs: f64 = 0.0;
    let mut total_cost: f64 = 0.0;
    let mut active_since: Option<String> = None;

    for sess in sessions {
        let Ok(start_dt) = DateTime::parse_from_rfc3339(&sess.started_at) else {
            continue;
        };
        let start_utc = start_dt.with_timezone(&Utc);
        let end_utc = match sess.stopped_at.as_deref() {
            Some(stopped) => match DateTime::parse_from_rfc3339(stopped) {
                Ok(dt) => dt.with_timezone(&Utc),
                Err(_) => continue,
            },
            None => {
                if active_since.is_none() {
                    active_since = Some(sess.started_at.clone());
                }
                now
            }
        };

        if end_utc <= month_start || start_utc >= now {
            continue;
        }
        let clamped_start = if start_utc < month_start {
            month_start
        } else {
            start_utc
        };
        let clamped_end = if end_utc > now { now } else { end_utc };
        if clamped_end <= clamped_start {
            continue;
        }
        let secs = (clamped_end - clamped_start).num_milliseconds().max(0) as f64 / 1000.0;
        let hrs = secs / 3600.0;
        total_secs += secs;
        total_cost += hrs * sess.hourly_rate_usd.max(0.0);
    }

    let month_hours = (total_secs / 3600.0 * 100.0).round() / 100.0;
    let estimated_cost_usd = (total_cost * 100.0).round() / 100.0;
    let clean_budget = if budget_usd.is_finite() && budget_usd >= 0.0 {
        budget_usd
    } else {
        40.0
    };
    let remaining_usd = ((clean_budget - estimated_cost_usd).max(0.0) * 100.0).round() / 100.0;

    CloudUsageSummary {
        month_hours,
        estimated_cost_usd,
        budget_usd: clean_budget,
        remaining_usd,
        hourly_rate_usd: current_hourly_rate_usd.max(0.0),
        active_since,
    }
}

#[derive(Clone)]
pub struct Database {
    pub conn: Arc<Mutex<Connection>>,
    pub attachments_dir: PathBuf,
    pub bots_dir: PathBuf,
    pub(crate) secret_key: [u8; 32],
}

impl Database {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("create data dir: {e}"))?;
        let attachments_dir = data_dir.join("attachments");
        fs::create_dir_all(&attachments_dir).map_err(|e| format!("create attachments dir: {e}"))?;
        #[cfg(test)]
        let bots_dir = std::env::var("CLANKERS_BOTS_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("bots"));
        #[cfg(not(test))]
        let bots_dir = crate::bot_code::bots_base_dir();
        let secret_key = load_or_create_secret_key(data_dir)?;

        let db_path = data_dir.join("clankers.db");
        let conn = Connection::open(db_path).map_err(|e| format!("open sqlite: {e}"))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            attachments_dir,
            bots_dir,
            secret_key,
        };
        db.init_schema()?;
        db.seed_if_empty()?;
        db.ensure_v2_seed()?;
        db.ensure_v3_persona_migration()?;
        db.ensure_v4_teams_seed()?;
        db.ensure_v5_plan_execute_personas()?;
        db.ensure_v6_neon_hydrogen_models()?;
        db.ensure_v7_remove_chief_of_staff()?;
        db.ensure_builtin_connectors()?;
        db.ensure_all_bot_code_dirs();
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let tmp = std::env::temp_dir().join(format!("clankers-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let bots_dir = tmp.join("bots");
        let secret_key = load_or_create_secret_key(&tmp)?;
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            attachments_dir: tmp,
            bots_dir,
            secret_key,
        };
        db.init_schema()?;
        db.seed_if_empty()?;
        db.ensure_v2_seed()?;
        db.ensure_v3_persona_migration()?;
        db.ensure_v4_teams_seed()?;
        db.ensure_v5_plan_execute_personas()?;
        db.ensure_v6_neon_hydrogen_models()?;
        db.ensure_v7_remove_chief_of_staff()?;
        db.ensure_builtin_connectors()?;
        db.ensure_all_bot_code_dirs();
        Ok(db)
    }

    fn ensure_all_bot_code_dirs(&self) {
        if let Ok(bots) = self.list_bots_with_hidden(true) {
            for bot in bots {
                let _ = crate::bot_code::ensure_bot_code_dir(self, &bot);
            }
        }
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA temp_store = MEMORY;
            PRAGMA cache_size = -16000;
            PRAGMA mmap_size = 67108864;
            PRAGMA busy_timeout = 5000;
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS bots (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                shape TEXT NOT NULL,
                color TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                system_prompt TEXT NOT NULL DEFAULT '',
                is_private INTEGER NOT NULL DEFAULT 1,
                pinned INTEGER NOT NULL DEFAULT 0,
                section TEXT,
                hidden INTEGER NOT NULL DEFAULT 0,
                unread_count INTEGER NOT NULL DEFAULT 0,
                voice TEXT NOT NULL DEFAULT 'Liora',
                voice_speed TEXT NOT NULL DEFAULT '1.0x',
                language TEXT NOT NULL DEFAULT 'Auto-detect',
                computer_status TEXT NOT NULL DEFAULT 'asleep',
                last_message_preview TEXT NOT NULL DEFAULT '',
                last_message_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                reply_to_id TEXT,
                attachments_json TEXT NOT NULL DEFAULT '[]',
                card_json TEXT,
                reactions_json TEXT NOT NULL DEFAULT '[]',
                request_id TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_messages_bot_created ON messages(bot_id, created_at);

            CREATE TABLE IF NOT EXISTS routines (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                title TEXT NOT NULL,
                schedule_label TEXT NOT NULL,
                prompt TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                interval_minutes INTEGER NOT NULL DEFAULT 1440,
                last_run_at TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS skills (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                instructions TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS connectors (
                id TEXT PRIMARY KEY,
                bot_id TEXT,
                app_id TEXT NOT NULL,
                name TEXT NOT NULL,
                subtitle TEXT NOT NULL DEFAULT '',
                category TEXT NOT NULL DEFAULT 'Productivity',
                icon_key TEXT NOT NULL DEFAULT 'app',
                connected INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS vault_entries (
                id TEXT PRIMARY KEY,
                bot_id TEXT,
                label TEXT NOT NULL,
                url TEXT NOT NULL DEFAULT '',
                username TEXT NOT NULL,
                password TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS threads (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                slug TEXT NOT NULL,
                topic TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'active',
                created_by_bot_id TEXT,
                origin_message_id TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                unread_count INTEGER NOT NULL DEFAULT 0,
                last_message_preview TEXT NOT NULL DEFAULT '',
                last_message_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS thread_participants (
                thread_id TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                is_lead INTEGER NOT NULL DEFAULT 0,
                joined_at TEXT NOT NULL,
                PRIMARY KEY (thread_id, bot_id)
            );

            CREATE TABLE IF NOT EXISTS thread_messages (
                id TEXT PRIMARY KEY,
                thread_id TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                sender_type TEXT NOT NULL,
                sender_bot_id TEXT,
                sender_name TEXT NOT NULL,
                sender_shape TEXT,
                sender_color TEXT,
                sender_provider TEXT,
                content TEXT NOT NULL,
                reply_to_id TEXT,
                mentions_json TEXT NOT NULL DEFAULT '[]',
                attachments_json TEXT NOT NULL DEFAULT '[]',
                reactions_json TEXT NOT NULL DEFAULT '[]',
                metadata_json TEXT,
                request_id TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_thread_messages_thread_created ON thread_messages(thread_id, created_at);

            CREATE TABLE IF NOT EXISTS computer_logs (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                command TEXT NOT NULL,
                working_dir TEXT NOT NULL,
                status TEXT NOT NULL,
                exit_code INTEGER,
                stdout TEXT NOT NULL DEFAULT '',
                stderr TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                completed_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_computer_logs_bot_created ON computer_logs(bot_id, created_at DESC);

            CREATE TABLE IF NOT EXISTS bot_members (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                email TEXT NOT NULL DEFAULT '',
                role TEXT NOT NULL DEFAULT 'member',
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_bot_members_bot_created ON bot_members(bot_id, created_at DESC);

            CREATE TABLE IF NOT EXISTS teams (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                color TEXT NOT NULL DEFAULT '#1884fc',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS team_members (
                team_id TEXT NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                added_at TEXT NOT NULL,
                PRIMARY KEY (team_id, bot_id)
            );
            CREATE INDEX IF NOT EXISTS idx_team_members_team ON team_members(team_id);

            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                path TEXT NOT NULL,
                color TEXT NOT NULL DEFAULT '#1884fc',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS team_projects (
                team_id TEXT NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                added_at TEXT NOT NULL,
                PRIMARY KEY (team_id, project_id)
            );
            CREATE INDEX IF NOT EXISTS idx_team_projects_team ON team_projects(team_id);
            CREATE TABLE IF NOT EXISTS thread_projects (
                thread_id TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                added_at TEXT NOT NULL,
                PRIMARY KEY (thread_id, project_id)
            );
            CREATE INDEX IF NOT EXISTS idx_thread_projects_thread ON thread_projects(thread_id);

            CREATE TABLE IF NOT EXISTS thread_decisions (
                id TEXT PRIMARY KEY,
                thread_id TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                side_thread_id TEXT REFERENCES threads(id) ON DELETE SET NULL,
                source_message_id TEXT,
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'open',
                resolution TEXT NOT NULL DEFAULT '',
                sub_thread_id TEXT REFERENCES threads(id) ON DELETE SET NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                resolved_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_thread_decisions_thread ON thread_decisions(thread_id, status, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_thread_decisions_side ON thread_decisions(side_thread_id, status, created_at DESC);

            CREATE TABLE IF NOT EXISTS artifacts (
                id TEXT PRIMARY KEY,
                scope_type TEXT NOT NULL DEFAULT 'global',
                scope_id TEXT,
                message_id TEXT,
                created_by_bot_id TEXT,
                title TEXT NOT NULL,
                kind TEXT NOT NULL,
                source_type TEXT NOT NULL,
                url TEXT,
                file_path TEXT,
                content TEXT,
                language TEXT,
                preview_token TEXT NOT NULL UNIQUE,
                pinned INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_artifacts_scope ON artifacts(scope_type, scope_id, pinned DESC, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_artifacts_message ON artifacts(message_id, created_at ASC);

            CREATE TABLE IF NOT EXISTS agent_runs (
                id TEXT PRIMARY KEY,
                scope_type TEXT NOT NULL,
                scope_id TEXT NOT NULL,
                status TEXT NOT NULL,
                trigger_message_id TEXT,
                state_json TEXT NOT NULL,
                active_bot_id TEXT,
                active_bot_name TEXT,
                active_activity TEXT,
                partial_output TEXT NOT NULL DEFAULT '',
                attempt_count INTEGER NOT NULL DEFAULT 0,
                last_error TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                completed_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_agent_runs_status ON agent_runs(status, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_agent_runs_scope ON agent_runs(scope_type, scope_id, status);

            CREATE TABLE IF NOT EXISTS cloud_usage_sessions (
                id TEXT PRIMARY KEY,
                started_at TEXT NOT NULL,
                stopped_at TEXT,
                provider TEXT NOT NULL,
                machine_type TEXT NOT NULL DEFAULT '',
                hourly_rate_usd REAL NOT NULL DEFAULT 0.0
            );
            CREATE INDEX IF NOT EXISTS idx_cloud_usage_sessions_started ON cloud_usage_sessions(started_at DESC);

            CREATE TABLE IF NOT EXISTS linear_repo_mappings (
                id TEXT PRIMARY KEY,
                linear_scope_type TEXT NOT NULL,
                linear_scope_id TEXT NOT NULL,
                linear_scope_name TEXT NOT NULL DEFAULT '',
                project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
                repo_path TEXT NOT NULL DEFAULT '',
                clankers_team_id TEXT REFERENCES teams(id) ON DELETE SET NULL,
                default_model TEXT NOT NULL DEFAULT 'neon',
                auto_sync_status INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(linear_scope_type, linear_scope_id)
            );
            CREATE INDEX IF NOT EXISTS idx_linear_repo_mappings_scope ON linear_repo_mappings(linear_scope_type, linear_scope_id);

            CREATE TABLE IF NOT EXISTS linear_awaiting_inputs (
                id TEXT PRIMARY KEY,
                thread_id TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                linear_issue_id TEXT NOT NULL,
                linear_issue_identifier TEXT NOT NULL DEFAULT '',
                question_comment_id TEXT,
                question_body TEXT NOT NULL,
                mentioned_users_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL DEFAULT 'waiting',
                response_comment_id TEXT,
                response_author TEXT,
                response_body TEXT,
                created_at TEXT NOT NULL,
                answered_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_linear_awaiting_issue_status ON linear_awaiting_inputs(linear_issue_id, status);
            CREATE INDEX IF NOT EXISTS idx_linear_awaiting_thread_status ON linear_awaiting_inputs(thread_id, status);

            CREATE TABLE IF NOT EXISTS bot_triggers (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                prompt_template TEXT NOT NULL,
                interval_minutes INTEGER NOT NULL DEFAULT 60,
                webhook_secret TEXT,
                query_type TEXT,
                query_config_json TEXT NOT NULL DEFAULT '{}',
                only_on_change INTEGER NOT NULL DEFAULT 0,
                last_query_hash TEXT,
                last_run_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_bot_triggers_bot_enabled ON bot_triggers(bot_id, enabled);

            CREATE TABLE IF NOT EXISTS bot_job_runs (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                trigger_id TEXT,
                trigger_name TEXT NOT NULL DEFAULT '',
                trigger_kind TEXT NOT NULL DEFAULT 'manual',
                status TEXT NOT NULL DEFAULT 'running',
                input_preview TEXT NOT NULL DEFAULT '',
                output_preview TEXT NOT NULL DEFAULT '',
                error TEXT,
                started_at TEXT NOT NULL,
                finished_at TEXT,
                duration_ms INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_bot_job_runs_bot_started ON bot_job_runs(bot_id, started_at DESC);
            ",
        )
        .map_err(|e| format!("init schema: {e}"))?;

        ensure_columns(
            &conn,
            "bots",
            &[
                ("role", "TEXT NOT NULL DEFAULT 'specialist'"),
                ("provider", "TEXT"),
                ("model", "TEXT"),
                ("working_dir", "TEXT"),
                ("antigravity_model", "TEXT"),
                ("computer_target", "TEXT NOT NULL DEFAULT 'local'"),
                ("code_dir", "TEXT"),
            ],
        )?;
        ensure_columns(&conn, "messages", &[("thread_ref_json", "TEXT")])?;
        ensure_columns(&conn, "connectors", &[("credentials", "TEXT")])?;
        ensure_columns(
            &conn,
            "threads",
            &[
                ("parent_thread_id", "TEXT"),
                ("parent_message_id", "TEXT"),
                ("decision_id", "TEXT"),
                ("execution_mode", "TEXT NOT NULL DEFAULT 'orchestrated'"),
                ("acp_working_dir", "TEXT"),
                ("workflow_json", "TEXT"),
                ("worktree_branch", "TEXT"),
                ("worktree_base_repo", "TEXT"),
                ("linear_issue_id", "TEXT"),
                ("linear_issue_identifier", "TEXT"),
                ("linear_issue_url", "TEXT"),
                ("linear_team_id", "TEXT"),
                ("linear_project_id", "TEXT"),
            ],
        )?;
        ensure_columns(
            &conn,
            "thread_decisions",
            &[
                ("category", "TEXT NOT NULL DEFAULT 'product'"),
                ("refines_layer", "TEXT"),
                ("refines_section", "TEXT"),
                ("proposed_change", "TEXT"),
            ],
        )?;
        conn.execute_batch(
            "
            CREATE INDEX IF NOT EXISTS idx_bots_updated_at ON bots(updated_at);
            CREATE INDEX IF NOT EXISTS idx_threads_updated_at ON threads(updated_at);
            CREATE INDEX IF NOT EXISTS idx_threads_pinned_last_msg ON threads(pinned DESC, last_message_at DESC);
            CREATE INDEX IF NOT EXISTS idx_threads_parent ON threads(parent_thread_id, last_message_at DESC);
            CREATE INDEX IF NOT EXISTS idx_threads_parent_msg ON threads(parent_message_id);
            CREATE INDEX IF NOT EXISTS idx_threads_decision ON threads(decision_id);
            CREATE INDEX IF NOT EXISTS idx_threads_linear_issue ON threads(linear_issue_id);
            CREATE INDEX IF NOT EXISTS idx_thread_messages_meta_created ON thread_messages(created_at DESC) WHERE metadata_json IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_thread_participants_bot ON thread_participants(bot_id);
            CREATE INDEX IF NOT EXISTS idx_thread_decisions_sub_thread ON thread_decisions(sub_thread_id);
            CREATE INDEX IF NOT EXISTS idx_routines_bot ON routines(bot_id);
            CREATE INDEX IF NOT EXISTS idx_routines_enabled ON routines(enabled);
            CREATE INDEX IF NOT EXISTS idx_skills_bot_enabled ON skills(bot_id, enabled);
            CREATE INDEX IF NOT EXISTS idx_connectors_bot ON connectors(bot_id);
            CREATE INDEX IF NOT EXISTS idx_vault_entries_bot ON vault_entries(bot_id);
            ",
        )
        .map_err(|e| format!("create indexes: {e}"))?;
        conn.execute_batch(BOT_LESSONS_SCHEMA_SQL)
            .map_err(|e| format!("init bot_lessons schema: {e}"))?;
        ensure_columns(&conn, "bot_lessons", &[("project_id", "TEXT")])?;
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_bot_lessons_project ON bot_lessons(project_id, enabled, updated_at DESC);",
        )
        .map_err(|e| format!("create bot_lessons project index: {e}"))?;
        Ok(())
    }

    fn seed_if_empty(&self) -> Result<(), String> {
        let already_seeded: bool = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let bot_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            let settings_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            let seeded_flag: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM settings WHERE key IN ('seeded_v1', 'migration_v2_chief_threads', 'migration_v3_personas', 'migration_v4_teams')",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            bot_count > 0 || settings_count > 0 || seeded_flag > 0
        };
        if already_seeded {
            return Ok(());
        }

        // Write a crisp sample preview SVG image for QA Reviewer
        let sample_svg_name = "qa-register-preview.svg";
        let sample_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360" viewBox="0 0 640 360">
  <rect width="640" height="360" rx="16" fill="#d7f7e6"/>
  <rect x="64" y="34" width="246" height="292" rx="12" fill="#ffffff"/>
  <rect x="330" y="34" width="246" height="210" rx="12" fill="#ffffff"/>
  <text x="86" y="72" font-family="-apple-system,sans-serif" font-size="16" font-weight="700" fill="#111827">Let's get you started</text>
  <text x="86" y="92" font-family="-apple-system,sans-serif" font-size="10" fill="#6b7280">Free for 14 days, then monthly. Cancel anytime.</text>
  <rect x="86" y="108" width="96" height="24" rx="6" fill="#f3f4f6" stroke="#e5e7eb"/>
  <rect x="190" y="108" width="96" height="24" rx="6" fill="#111827"/>
  <text x="108" y="124" font-family="-apple-system,sans-serif" font-size="9" fill="#111827">Google</text>
  <text x="220" y="124" font-family="-apple-system,sans-serif" font-size="9" fill="#ffffff">Apple</text>
  <text x="86" y="156" font-family="-apple-system,sans-serif" font-size="9" fill="#374151">Email address</text>
  <rect x="86" y="162" width="200" height="26" rx="6" fill="#ffffff" stroke="#d1d5db"/>
  <text x="86" y="206" font-family="-apple-system,sans-serif" font-size="9" fill="#374151">Create a password</text>
  <rect x="86" y="212" width="200" height="26" rx="6" fill="#ffffff" stroke="#d1d5db"/>
  <rect x="86" y="256" width="200" height="30" rx="15" fill="#00b67a"/>
  <text x="166" y="275" font-family="-apple-system,sans-serif" font-size="11" font-weight="600" fill="#ffffff">Continue →</text>
  <text x="352" y="72" font-family="-apple-system,sans-serif" font-size="13" font-weight="700" fill="#111827">Staging /register Check</text>
  <text x="352" y="92" font-family="-apple-system,sans-serif" font-size="10" fill="#059669">● Form hydrated cleanly (0 console errors)</text>
  <rect x="352" y="112" width="202" height="34" rx="8" fill="#f0fdf4"/>
  <text x="364" y="133" font-family="-apple-system,sans-serif" font-size="10" fill="#166534">1. Account signup form rendered</text>
  <rect x="352" y="154" width="202" height="34" rx="8" fill="#f9fafb"/>
  <text x="364" y="175" font-family="-apple-system,sans-serif" font-size="10" fill="#374151">2. OAuth buttons interactive</text>
  <rect x="352" y="196" width="202" height="34" rx="8" fill="#f9fafb"/>
  <text x="364" y="217" font-family="-apple-system,sans-serif" font-size="10" fill="#374151">3. SSR still returns Loading...</text>
</svg>"##;
        let _ = fs::write(self.attachments_dir.join(sample_svg_name), sample_svg);

        let now = Utc::now();
        let t_qa_1 = (now - Duration::days(8)).to_rfc3339();
        let t_qa_2 = (now - Duration::days(1) - Duration::hours(13)).to_rfc3339();
        let t_qa_3 = (now - Duration::hours(13)).to_rfc3339();
        let t_research = (now - Duration::days(1)).to_rfc3339();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Save default settings
        let default_settings = AppSettings::default();
        let settings_json = serde_json::to_string(&default_settings).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('app', ?1)",
            params![settings_json],
        )
        .map_err(|e| e.to_string())?;

        // Seed QA Reviewer and Researcher personas (Chief of Staff, Tech Lead, and Builder are seeded in ensure_v2_seed)
        let bots = vec![
            (
                "bot-qa-reviewer",
                "QA Reviewer",
                "square",
                "#fc2c3e",
                "Audits diffs, hunts edge cases, writes tests, and verifies staging builds and regressions.",
                "You are QA Reviewer, a meticulous quality engineer who audits diffs, hunts edge cases, writes targeted tests, and verifies staging deployments for regressions.",
                0i64,
                "One change on staging today: in a real browser...",
                &t_qa_3,
                None::<&str>,
            ),
            (
                "bot-researcher",
                "Researcher",
                "diamond",
                "#13b8a3",
                "Runs deep technical research, benchmarks, competitive analysis, and crisp synthesis.",
                "You are Researcher, a deep technical analyst specializing in benchmarks, competitive analysis, primary-source investigation, and concise synthesis.",
                0i64,
                "Nothing from yesterday's benchmark run flagged...",
                &t_research,
                None::<&str>,
            ),
        ];

        for (id, name, shape, color, desc, prompt, unread, preview, ts, model) in bots {
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, ?7, ?8, ?9, ?9, ?9, 'specialist', NULL, ?10, NULL)",
                params![id, name, shape, color, desc, prompt, unread, preview, ts, model],
            )
            .map_err(|e| e.to_string())?;
        }

        // Seed messages for QA Reviewer
        let sample_attachment = Attachment {
            id: "att-qa-1".to_string(),
            filename: sample_svg_name.to_string(),
            original_name: "Staging register page screenshot.svg".to_string(),
            mime: "image/svg+xml".to_string(),
            size: sample_svg.len() as u64,
            url: format!("/api/attachments/{}", sample_svg_name),
            is_image: true,
            source: "user".to_string(),
            created_at: t_qa_3.clone(),
        };
        let att_json = serde_json::to_string(&vec![sample_attachment]).unwrap();

        conn.execute(
            "INSERT INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES (?1, 'bot-qa-reviewer', 'assistant', ?2, '[]', '[]', ?3, ?4)",
            params![
                "msg-qa-1",
                "No new bugs on staging today. Everything on the 18 Nov list is still open, and the `/register` page still loads as just \"Loading...\" until the app's scripts run, as traced earlier.",
                "req_qa_001",
                t_qa_1
            ],
        ).map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES (?1, 'bot-qa-reviewer', 'assistant', ?2, ?3, '[]', ?4, ?5)",
            params![
                "msg-qa-2",
                "One change on staging today: in a real browser, `/register` now loads the full sign-up form instead of hanging on \"Loading...\". I saw no errors. The server still sends just \"Loading...\" in the HTML, though, so anyone on a slow connection or with JavaScript off will still see it. Everything else from the 18 Nov list is still open, and I found no new bugs.",
                att_json,
                "req_qa_002",
                t_qa_3
            ],
        ).map_err(|e| e.to_string())?;

        // Seed a routine for QA Reviewer
        conn.execute(
            "INSERT INTO routines (id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, created_at)
             VALUES ('rtn-qa-1', 'bot-qa-reviewer', 'Daily staging QA', 'Weekdays around 9:00 AM', 'Run a quick check on staging and report any regressions.', 1, 1440, ?1)",
            params![t_qa_2],
        ).map_err(|e| e.to_string())?;

        // Seed starter message for Researcher
        conn.execute(
            "INSERT INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES ('msg-researcher-1', 'bot-researcher', 'assistant', ?1, '[]', '[]', 'req_msg-researcher-1', ?2)",
            params![
                "Nothing from yesterday's benchmark run flagged a regression. Tag `@Researcher` in any thread if you want a side-by-side latency breakdown or competitive analysis.",
                t_research
            ],
        ).map_err(|e| e.to_string())?;

        // Seed connectors catalog
        let connectors = vec![
            ("conn-gmail", "gmail", "Gmail", "Used by 1 teammate", "Communication", "gmail", 0),
            ("conn-gdrive", "gdrive", "Google Drive", "Used by 1 teammate", "Productivity", "gdrive", 0),
            ("conn-notion", "notion", "Notion", "Used by 1 teammate", "Productivity", "notion", 0),
            ("conn-vercel", "vercel", "Vercel", "Used by 1 teammate", "Developer tools", "vercel", 1),
            ("conn-datadog", "datadog", "Datadog", "Monitor logs and alerts", "Developer tools", "datadog", 0),
            ("conn-superpowers", "superpowers", "Superpowers", "Automation workflows", "Productivity", "superpowers", 1),
            ("conn-messages", "messages", "Messages", "Read and reply to texts", "Mac", "messages", 0),
            ("conn-notes", "notes", "Notes", "Find and save notes", "Mac", "notes", 1),
            ("conn-reminders", "reminders", "Reminders", "Set and check reminders", "Mac", "reminders", 0),
            ("conn-calendar", "calendar", "Calendar", "See your day and add events", "Mac", "calendar", 1),
            ("conn-location", "location", "Location", "Find places near you", "Mac", "location", 0),
            ("conn-contacts", "contacts", "Contacts", "Look up the people you ask about", "Mac", "contacts", 0),
            ("conn-slack", "slack", "Slack", "Read channels and post updates", "Communication", "slack", 1),
            ("conn-linear", "linear", "Linear", "Track issues and cycles", "Developer tools", "linear", 1),
            ("conn-github", "github", "GitHub", "Review PRs and repos", "Developer tools", "github", 1),
            ("conn-1password", "1password", "1Password", "Secure vault credentials", "Password managers", "1password", 0),
            ("conn-figma", "figma", "Figma", "Inspect design files", "Design & media", "figma", 0),
        ];
        for (id, app_id, name, subtitle, cat, icon, connected) in connectors {
            conn.execute(
                "INSERT INTO connectors (id, bot_id, app_id, name, subtitle, category, icon_key, connected)
                 VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, app_id, name, subtitle, cat, icon, connected],
            ).map_err(|e| e.to_string())?;
        }

        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('seeded_v1', '\"done\"')",
            [],
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    pub fn ensure_v2_seed(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let already: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'migration_v2_chief_threads'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if already.is_some() {
            return Ok(());
        }

        let now = Utc::now();
        let t_lead = (now - Duration::minutes(12)).to_rfc3339();
        let t_builder = (now - Duration::minutes(18)).to_rfc3339();

        // Seed Tech Lead and Builder personas
        conn.execute(
            "INSERT OR IGNORE INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir, antigravity_model)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, ?7, ?8, ?8, ?8, 'specialist', NULL, NULL, NULL, 'pro')",
            params![
                "bot-tech-lead",
                "Tech Lead",
                "flower",
                "#1884fc",
                "Plan-Execute lead: investigates read-only, architects plans, and reviews Builder's checkpoints.",
                "You are Tech Lead, the Planning & Review lead. Own architecture, system design, trade-offs, read-only investigation, actionable implementation plans, and rigorous code review of Builder's work.",
                "Ready for architecture reviews, system design, and engineering trade-offs.",
                t_lead
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES ('msg-tech-lead-welcome', 'bot-tech-lead', 'assistant', ?1, '[]', '[]', 'req_tech_lead_001', ?2)",
            params![
                "Ready for architecture, system design, trade-offs, and technical reviews. Tag `@Tech Lead` in any thread to align on design before building.",
                t_lead
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir, antigravity_model)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, ?7, ?8, ?8, ?8, 'specialist', NULL, NULL, NULL, 'flash')",
            params![
                "bot-builder",
                "Builder",
                "hexagon",
                "#f9670e",
                "Plan-Execute builder: carries out Tech Lead's plans step-by-step and verifies every change.",
                "You are Builder, the Execution engineer. Own pragmatic full-stack implementation, debugging, refactoring, and verifying every change with real build and test output.",
                "Ready for full-stack implementation, debugging, refactoring, and shipping code.",
                t_builder
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES ('msg-builder-welcome', 'bot-builder', 'assistant', ?1, '[]', '[]', 'req_builder_001', ?2)",
            params![
                "Ready for pragmatic full-stack implementation, debugging, refactoring, and shipping code. Tag `@Builder` in any thread or message me directly with a repo path or diff.",
                t_builder
            ],
        )
        .map_err(|e| e.to_string())?;

        // Ensure global AI Agent connector (Antigravity ACP)
        conn.execute(
            "INSERT OR IGNORE INTO connectors (id, bot_id, app_id, name, subtitle, category, icon_key, connected)
             VALUES ('conn-antigravity', NULL, 'antigravity', 'Antigravity', 'Autonomous research & workspace agent (ACP)', 'AI Agents', 'antigravity', 1)",
            [],
        )
        .map_err(|e| e.to_string())?;

        // Seed 2 realistic starter threads
        let t_lr_1 = (now - Duration::hours(3)).to_rfc3339();
        let t_lr_2 = (now - Duration::hours(2) - Duration::minutes(40)).to_rfc3339();
        let t_lr_3 = (now - Duration::hours(2) - Duration::minutes(15)).to_rfc3339();

        conn.execute(
            "INSERT OR IGNORE INTO threads (id, title, slug, topic, status, created_by_bot_id, origin_message_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at)
             VALUES ('thr-launch-readiness', 'Launch Readiness', 'launch-readiness', 'Pre-launch QA, staging verification, and final engineering sign-off', 'active', 'bot-tech-lead', NULL, 1, 0, ?1, ?2, ?3, ?2)",
            params![
                "Staging /register hydrates cleanly with 0 console errors; SSR fallback ticket tracked.",
                t_lr_3,
                t_lr_1
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
             VALUES ('thr-launch-readiness', 'bot-tech-lead', 1, ?1)",
            params![t_lr_1],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
             VALUES ('thr-launch-readiness', 'bot-builder', 0, ?1)",
            params![t_lr_1],
        )
        .map_err(|e| e.to_string())?;
        let has_qa: bool = conn
            .query_row("SELECT COUNT(*) FROM bots WHERE id = 'bot-qa-reviewer'", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            > 0;
        if has_qa {
            conn.execute(
                "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                 VALUES ('thr-launch-readiness', 'bot-qa-reviewer', 0, ?1)",
                params![t_lr_1],
            )
            .map_err(|e| e.to_string())?;
        }

        let lr_msgs = vec![
            (
                "tmsg-lr-1",
                "bot-tech-lead",
                "Tech Lead",
                "flower",
                "#1884fc",
                None::<&str>,
                "Spinning up **#launch-readiness** to coordinate final pre-release checks. @Builder please verify build & API health; @QA Reviewer please confirm staging `/register` sign-off.",
                r#"["bot-builder","bot-qa-reviewer"]"#,
                &t_lr_1,
            ),
            (
                "tmsg-lr-2",
                "bot-builder",
                "Builder",
                "hexagon",
                "#f9670e",
                None::<&str>,
                "Backend & frontend builds are green. All migration checks pass idempotently on both fresh and existing SQLite databases.",
                "[]",
                &t_lr_2,
            ),
            (
                "tmsg-lr-3",
                if has_qa { "bot-qa-reviewer" } else { "bot-tech-lead" },
                if has_qa { "QA Reviewer" } else { "Tech Lead" },
                if has_qa { "square" } else { "flower" },
                if has_qa { "#fc2c3e" } else { "#1884fc" },
                None::<&str>,
                "Staging `/register` hydrates cleanly with 0 console errors; SSR fallback ticket is tracked for the follow-up sprint. Ready to ship!",
                "[]",
                &t_lr_3,
            ),
        ];
        for (mid, bid, bname, bshape, bcolor, bprov, content, mentions_json, ts) in lr_msgs {
            conn.execute(
                "INSERT OR IGNORE INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider, content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at)
                 VALUES (?1, 'thr-launch-readiness', 'bot', ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, '[]', '[]', NULL, ?9, ?10)",
                params![mid, bid, bname, bshape, bcolor, bprov, content, mentions_json, format!("req_{mid}"), ts],
            )
            .map_err(|e| e.to_string())?;
        }

        let t_ar_1 = (now - Duration::hours(1) - Duration::minutes(20)).to_rfc3339();
        let t_ar_2 = (now - Duration::hours(1) - Duration::minutes(5)).to_rfc3339();
        let t_ar_3 = (now - Duration::minutes(42)).to_rfc3339();

        conn.execute(
            "INSERT OR IGNORE INTO threads (id, title, slug, topic, status, created_by_bot_id, origin_message_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at)
             VALUES ('thr-architecture-review', 'Architecture Review', 'architecture-review', 'System design, trade-offs, and implementation handoff across the team', 'active', 'bot-tech-lead', NULL, 0, 1, ?1, ?2, ?3, ?2)",
            params![
                "Aligned on splitting system design & reviews to @Tech Lead, implementation to @Builder, and benchmarks to @Researcher.",
                t_ar_3,
                t_ar_1
            ],
        )
        .map_err(|e| e.to_string())?;

        for (bid, is_lead) in [
            ("bot-tech-lead", 1i64),
            ("bot-builder", 0i64),
        ] {
            conn.execute(
                "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                 VALUES ('thr-architecture-review', ?1, ?2, ?3)",
                params![bid, is_lead, t_ar_1],
            )
            .map_err(|e| e.to_string())?;
        }
        let has_researcher: bool = conn
            .query_row("SELECT COUNT(*) FROM bots WHERE id = 'bot-researcher'", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            > 0;
        if has_researcher {
            conn.execute(
                "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                 VALUES ('thr-architecture-review', 'bot-researcher', 0, ?1)",
                params![t_ar_1],
            )
            .map_err(|e| e.to_string())?;
        }

        let ar_msgs = vec![
            (
                "tmsg-ar-1",
                "bot-tech-lead",
                "Tech Lead",
                "flower",
                "#1884fc",
                None::<&str>,
                "Opened **#architecture-review** so @Tech Lead, @Builder, and @Researcher have a clean contract for multi-step technical work.",
                r#"["bot-tech-lead","bot-builder","bot-researcher"]"#,
                &t_ar_1,
            ),
            (
                "tmsg-ar-2",
                "bot-builder",
                "Builder",
                "hexagon",
                "#f9670e",
                None::<&str>,
                "I'll handle local repository inspection, targeted implementation diffs, and test verification once the design is locked.",
                "[]",
                &t_ar_2,
            ),
            (
                "tmsg-ar-3",
                "bot-tech-lead",
                "Tech Lead",
                "flower",
                "#1884fc",
                None::<&str>,
                "Aligned on splitting system design & reviews to @Tech Lead, implementation to @Builder, and benchmarks to @Researcher. Ready whenever you kick off a workstream.",
                r#"["bot-tech-lead","bot-builder","bot-researcher"]"#,
                &t_ar_3,
            ),
        ];
        for (mid, bid, bname, bshape, bcolor, bprov, content, mentions_json, ts) in ar_msgs {
            conn.execute(
                "INSERT OR IGNORE INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider, content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at)
                 VALUES (?1, 'thr-architecture-review', 'bot', ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, '[]', '[]', NULL, ?9, ?10)",
                params![mid, bid, bname, bshape, bcolor, bprov, content, mentions_json, format!("req_{mid}"), ts],
            )
            .map_err(|e| e.to_string())?;
        }

        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('migration_v2_chief_threads', '\"done\"')",
            [],
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    pub fn ensure_v3_persona_migration(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let already: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'migration_v3_personas'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if already.is_some() {
            return Ok(());
        }

        // Upgrade untouched legacy seeded bots in-place WITHOUT ever resurrecting deleted bots
        conn.execute(
            "UPDATE bots
             SET name = 'Builder',
                 description = 'Pragmatic full-stack implementation, debugging, refactoring, and shipping code.',
                 system_prompt = 'You are Builder, a pragmatic full-stack software engineer focused on clean implementation, debugging, refactoring, and shipping reliable code.',
                 last_message_preview = 'Ready for full-stack implementation, debugging, refactoring, and shipping code.',
                 provider = NULL,
                 model = NULL
             WHERE id = 'bot-claude-code' AND name = 'Claude Code'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE bots
             SET name = 'Tech Lead',
                 description = 'Architecture, system design, trade-off analysis, and technical reviews.',
                 system_prompt = 'You are Tech Lead, a principal systems architect specializing in architecture, system design, engineering trade-offs, and high-signal technical reviews.',
                 last_message_preview = 'Ready for architecture reviews, system design, and engineering trade-offs.',
                 provider = NULL,
                 model = NULL
             WHERE id = 'bot-antigravity' AND name = 'Antigravity'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE bots
             SET name = 'QA Reviewer',
                 description = 'Audits diffs, hunts edge cases, writes tests, and verifies staging builds and regressions.',
                 system_prompt = 'You are QA Reviewer, a meticulous quality engineer who audits diffs, hunts edge cases, writes targeted tests, and verifies staging deployments for regressions.'
             WHERE id = 'bot-qa-tester' AND name = 'QA Monitor'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE bots
             SET name = 'Researcher',
                 description = 'Runs deep technical research, benchmarks, competitive analysis, and crisp synthesis.',
                 system_prompt = 'You are Researcher, a deep technical analyst specializing in benchmarks, competitive analysis, primary-source investigation, and concise synthesis.'
             WHERE id = 'bot-research-scout' AND name = 'Research Scout'",
            [],
        )
        .map_err(|e| e.to_string())?;

        // Update untouched Chief of Staff welcome message and legacy bot welcome messages
        conn.execute(
            "UPDATE messages
             SET content = 'Welcome! I''m your **Chief of Staff**. Tell me what you''re working on — a launch, a bug, a refactor, or a research track — and I''ll break it down and spin up a focused thread with **@Tech Lead**, **@Builder**, **@QA Reviewer**, and **@Researcher**.'
             WHERE id = 'msg-cos-welcome' AND content LIKE '%@Claude Code%'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE messages
             SET content = 'Ready for pragmatic full-stack implementation, debugging, refactoring, and shipping code. Tag `@Builder` in any thread or message me directly with a repo path or diff.'
             WHERE id = 'msg-claude-welcome' AND bot_id = 'bot-claude-code' AND content LIKE '%@Claude Code%'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE messages
             SET content = 'Ready for architecture, system design, trade-offs, and technical reviews. Tag `@Tech Lead` in any thread to align on design before building.'
             WHERE id = 'msg-agy-welcome' AND bot_id = 'bot-antigravity' AND content LIKE '%@Antigravity%'",
            [],
        )
        .map_err(|e| e.to_string())?;

        // Upgrade legacy #agent-architecture thread -> #architecture-review
        conn.execute(
            "UPDATE threads
             SET title = 'Architecture Review',
                 slug = 'architecture-review',
                 topic = 'System design, trade-offs, and implementation handoff across the team',
                 last_message_preview = REPLACE(REPLACE(last_message_preview, '@Claude Code', '@Builder'), '@Antigravity', '@Tech Lead')
             WHERE id = 'thr-agent-architecture' AND slug = 'agent-architecture'",
            [],
        )
        .map_err(|e| e.to_string())?;

        // Update legacy seeded thread messages referencing @Claude Code / @Antigravity / @QA Monitor
        conn.execute(
            "UPDATE thread_messages
             SET content = REPLACE(
                     REPLACE(
                         REPLACE(
                             REPLACE(content, '@Claude Code', '@Builder'),
                             '@Antigravity', '@Tech Lead'
                         ),
                         '@QA Monitor', '@QA Reviewer'
                     ),
                     '#agent-architecture', '#architecture-review'
                 )
             WHERE id IN ('tmsg-lr-1', 'tmsg-lr-2', 'tmsg-lr-3', 'tmsg-aa-1', 'tmsg-aa-2', 'tmsg-aa-3')",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE thread_messages
             SET sender_name = 'Builder', sender_provider = NULL
             WHERE id IN ('tmsg-lr-2', 'tmsg-aa-2') AND sender_bot_id = 'bot-claude-code' AND sender_name = 'Claude Code'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE thread_messages
             SET sender_name = 'Tech Lead', sender_provider = NULL
             WHERE id = 'tmsg-aa-3' AND sender_bot_id = 'bot-antigravity' AND sender_name = 'Antigravity'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE thread_messages
             SET sender_name = 'QA Reviewer'
             WHERE id = 'tmsg-lr-3' AND sender_bot_id = 'bot-qa-tester' AND sender_name = 'QA Monitor'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('migration_v3_personas', '\"done\"')",
            [],
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Legacy migration marker kept for schema compatibility; fresh workspaces no longer seed
    /// multi-bot teams (chats run directly with a single primary LLM + Linear/repo context).
    pub fn ensure_v4_teams_seed(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let already: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'migration_v4_teams'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if already.is_some() {
            return Ok(());
        }
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('migration_v4_teams', '\"done\"')",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Idempotently upgrades default Tech Lead (`pro`, Plan & Review) and Builder (`flash`, Execute)
    /// personas so they mirror Antigravity's Plan-Execute orchestrator without touching custom prompts or models.
    pub fn ensure_v5_plan_execute_personas(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let already: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'migration_v5_plan_execute'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if already.is_some() {
            return Ok(());
        }

        conn.execute(
            "UPDATE bots
             SET antigravity_model = 'pro'
             WHERE id IN ('bot-tech-lead', 'bot-antigravity')
               AND name = 'Tech Lead'
               AND (antigravity_model IS NULL OR TRIM(antigravity_model) = '')",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE bots
             SET description = 'Plan-Execute lead: investigates read-only, architects plans, and reviews Builder''s checkpoints.',
                 system_prompt = 'You are Tech Lead, the Planning & Review lead. Own architecture, system design, trade-offs, read-only investigation, actionable implementation plans, and rigorous code review of Builder''s work.'
             WHERE id IN ('bot-tech-lead', 'bot-antigravity')
               AND name = 'Tech Lead'
               AND system_prompt = 'You are Tech Lead, a principal systems architect specializing in architecture, system design, engineering trade-offs, and high-signal technical reviews.'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE bots
             SET antigravity_model = 'flash'
             WHERE id IN ('bot-builder', 'bot-claude-code')
               AND name = 'Builder'
               AND (antigravity_model IS NULL OR TRIM(antigravity_model) = '')",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE bots
             SET description = 'Plan-Execute builder: carries out Tech Lead''s plans step-by-step and verifies every change.',
                 system_prompt = 'You are Builder, the Execution engineer. Own pragmatic full-stack implementation, debugging, refactoring, and verifying every change with real build and test output.'
             WHERE id IN ('bot-builder', 'bot-claude-code')
               AND name = 'Builder'
               AND system_prompt = 'You are Builder, a pragmatic full-stack software engineer focused on clean implementation, debugging, refactoring, and shipping reliable code.'",
            [],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('migration_v5_plan_execute', '\"done\"')",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Idempotently upgrades legacy `pro` / `flash` model defaults to `neon` (for coding)
    /// while preserving any custom user model overrides.
    pub fn ensure_v6_neon_hydrogen_models(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let already: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'migration_v6_neon_hydrogen'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if already.is_some() {
            return Ok(());
        }

        conn.execute(
            "UPDATE bots
             SET antigravity_model = 'neon'
             WHERE id IN ('bot-tech-lead', 'bot-antigravity', 'bot-builder', 'bot-claude-code')
               AND LOWER(TRIM(COALESCE(antigravity_model, ''))) IN ('pro', 'flash')",
            [],
        )
        .map_err(|e| e.to_string())?;

        if let Some(raw_app) = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
        {
            if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw_app) {
                let needs_upgrade = val
                    .get("antigravity_model")
                    .and_then(|v| v.as_str())
                    .map(|s| {
                        let low = s.trim().to_ascii_lowercase();
                        low == "flash" || low == "pro"
                    })
                    .unwrap_or(false);
                if needs_upgrade {
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert(
                            "antigravity_model".to_string(),
                            serde_json::Value::String("neon".to_string()),
                        );
                    }
                    if let Ok(updated_json) = serde_json::to_string(&val) {
                        let _ = conn.execute(
                            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('app', ?1)",
                            params![updated_json],
                        );
                    }
                }
            }
        }

        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('migration_v6_neon_hydrogen', '\"done\"')",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn ensure_v7_remove_chief_of_staff(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let already: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'migration_v7_remove_chief_of_staff'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if already.is_some() {
            return Ok(());
        }

        // Clean up seeded Chief of Staff cleanly (cascades from team_members, thread_participants, messages)
        let _ = conn.execute(
            "UPDATE threads SET created_by_bot_id = NULL WHERE created_by_bot_id = 'bot-chief-of-staff'",
            [],
        );
        let _ = conn.execute("DELETE FROM bots WHERE id = 'bot-chief-of-staff'", []);

        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('migration_v7_remove_chief_of_staff', '\"done\"')",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn row_to_bot(r: &rusqlite::Row<'_>) -> rusqlite::Result<Bot> {
        Ok(Bot {
            id: r.get(0)?,
            name: r.get(1)?,
            shape: r.get(2)?,
            color: r.get(3)?,
            description: r.get(4)?,
            system_prompt: r.get(5)?,
            is_private: r.get::<_, i64>(6)? != 0,
            pinned: r.get::<_, i64>(7)? != 0,
            section: r.get(8)?,
            hidden: r.get::<_, i64>(9)? != 0,
            unread_count: r.get(10)?,
            voice: r.get(11)?,
            voice_speed: r.get(12)?,
            language: r.get(13)?,
            computer_status: r.get(14)?,
            last_message_preview: r.get(15)?,
            last_message_at: r.get(16)?,
            created_at: r.get(17)?,
            updated_at: r.get(18)?,
            role: r.get::<_, Option<String>>(19)?.unwrap_or_else(|| "specialist".to_string()),
            provider: r.get(20)?,
            model: r.get(21)?,
            working_dir: r.get(22)?,
            antigravity_model: r.get(23)?,
            computer_target: normalize_computer_target(
                &r.get::<_, Option<String>>(24)?
                    .unwrap_or_else(default_computer_target),
            ),
            code_dir: r.get(25)?,
        })
    }

    fn ensure_builtin_connectors(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO connectors (id, bot_id, app_id, name, subtitle, category, icon_key, connected)
             VALUES ('conn-antigravity', NULL, 'antigravity', 'Antigravity', 'Autonomous research & workspace agent (ACP)', 'AI Agents', 'antigravity', 1)",
            [],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM connectors WHERE id IN ('conn-pi', 'conn-claude-code') OR app_id IN ('pi', 'claude-code')",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_bots(&self) -> Result<Vec<Bot>, String> {
        self.list_bots_with_hidden(false)
    }

    pub fn list_bots_with_hidden(&self, include_hidden: bool) -> Result<Vec<Bot>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = if include_hidden {
            "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                    section, hidden, unread_count, voice, voice_speed, language, computer_status,
                    last_message_preview, last_message_at, created_at, updated_at,
                    role, provider, model, working_dir, antigravity_model, computer_target, code_dir
             FROM bots
             ORDER BY pinned DESC, last_message_at DESC"
        } else {
            "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                    section, hidden, unread_count, voice, voice_speed, language, computer_status,
                    last_message_preview, last_message_at, created_at, updated_at,
                    role, provider, model, working_dir, antigravity_model, computer_target, code_dir
             FROM bots
             WHERE hidden = 0
             ORDER BY pinned DESC, last_message_at DESC"
        };
        let mut stmt = conn.prepare_cached(sql).map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], Self::row_to_bot)
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_bot(&self, id: &str) -> Result<Option<Bot>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                        section, hidden, unread_count, voice, voice_speed, language, computer_status,
                        last_message_preview, last_message_at, created_at, updated_at,
                        role, provider, model, working_dir, antigravity_model, computer_target, code_dir
                 FROM bots WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_row(params![id], Self::row_to_bot)
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn set_bot_code_dir(&self, bot_id: &str, code_dir: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE bots SET code_dir = ?1, updated_at = ?2 WHERE id = ?3",
            params![code_dir.trim(), now, bot_id.trim()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn create_bot(&self, req: CreateBotReq) -> Result<Bot, String> {
        let id = format!("bot-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Bot name cannot be empty".to_string());
        }
        let role = req
            .role
            .filter(|r| !r.trim().is_empty())
            .unwrap_or_else(|| "specialist".to_string());
        let computer_target = default_computer_target();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir, antigravity_model, computer_target)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, '', ?7, ?7, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![id, name, req.shape, req.color, req.description, req.system_prompt, now, role, req.provider, req.model, req.working_dir, req.antigravity_model, computer_target],
            )
            .map_err(|e| e.to_string())?;
        }
        let created = self.get_bot(&id)?.ok_or_else(|| "Bot not found".to_string())?;
        let _ = crate::bot_code::ensure_bot_code_dir(self, &created);
        self.get_bot(&id)?.ok_or_else(|| "Bot not found".to_string())
    }

    pub fn update_bot(&self, id: &str, req: UpdateBotReq) -> Result<Option<Bot>, String> {
        let existing = match self.get_bot(id)? {
            Some(b) => b,
            None => return Ok(None),
        };
        let now = Utc::now().to_rfc3339();
        let name = match req.name {
            Some(n) => {
                let trimmed = n.trim().to_string();
                if trimmed.is_empty() {
                    return Err("Bot name cannot be empty".to_string());
                }
                trimmed
            }
            None => existing.name,
        };
        let shape = req.shape.unwrap_or(existing.shape);
        let color = req.color.unwrap_or(existing.color);
        let description = req.description.unwrap_or(existing.description);
        let system_prompt = req.system_prompt.unwrap_or(existing.system_prompt);
        let is_private = req.is_private.unwrap_or(existing.is_private);
        let pinned = req.pinned.unwrap_or(existing.pinned);
        let section = req.section.unwrap_or(existing.section);
        let hidden = req.hidden.unwrap_or(existing.hidden);
        let unread_count = req.unread_count.unwrap_or(existing.unread_count);
        let voice = req.voice.unwrap_or(existing.voice);
        let voice_speed = req.voice_speed.unwrap_or(existing.voice_speed);
        let language = req.language.unwrap_or(existing.language);
        let computer_status = req.computer_status.unwrap_or(existing.computer_status);
        let role = req.role.unwrap_or(existing.role);
        let provider = req.provider.unwrap_or(existing.provider);
        let model = req.model.unwrap_or(existing.model);
        let working_dir = req.working_dir.unwrap_or(existing.working_dir);
        let antigravity_model = req.antigravity_model.unwrap_or(existing.antigravity_model);
        let computer_target = req
            .computer_target
            .as_deref()
            .map(normalize_computer_target)
            .unwrap_or(existing.computer_target);

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE bots SET name=?1, shape=?2, color=?3, description=?4, system_prompt=?5,
                 is_private=?6, pinned=?7, section=?8, hidden=?9, unread_count=?10,
                 voice=?11, voice_speed=?12, language=?13, computer_status=?14, updated_at=?15,
                 role=?16, provider=?17, model=?18, working_dir=?19, antigravity_model=?20,
                 computer_target=?21
                 WHERE id=?22",
                params![
                    name,
                    shape,
                    color,
                    description,
                    system_prompt,
                    is_private as i64,
                    pinned as i64,
                    section,
                    hidden as i64,
                    unread_count,
                    voice,
                    voice_speed,
                    language,
                    computer_status,
                    now,
                    role,
                    provider,
                    model,
                    working_dir,
                    antigravity_model,
                    computer_target,
                    id
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_bot(id)
    }

    pub fn delete_bot(&self, id: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM connectors WHERE bot_id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM vault_entries WHERE bot_id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE threads SET created_by_bot_id = NULL WHERE created_by_bot_id = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM artifacts WHERE scope_type = 'bot' AND scope_id = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        let n = tx
            .execute("DELETE FROM bots WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    fn row_to_message(r: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
        let att_str: String = r.get(5)?;
        let card_str: Option<String> = r.get(6)?;
        let react_str: String = r.get(7)?;
        let tref_str: Option<String> = r.get(10)?;
        Ok(Message {
            id: r.get(0)?,
            bot_id: r.get(1)?,
            role: r.get(2)?,
            content: r.get(3)?,
            reply_to_id: r.get(4)?,
            attachments: parse_json_vec(&att_str),
            card: card_str.and_then(|s| serde_json::from_str(&s).ok()),
            reactions: parse_json_vec(&react_str),
            request_id: r.get(8)?,
            created_at: r.get(9)?,
            thread_ref: tref_str.and_then(|s| serde_json::from_str(&s).ok()),
            artifacts: Vec::new(),
        })
    }

    pub fn list_messages(&self, bot_id: &str) -> Result<Vec<Message>, String> {
        self.list_messages_paginated(bot_id, None, None)
    }

    pub fn list_messages_paginated(
        &self,
        bot_id: &str,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<Vec<Message>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let lim = limit.map(|l| l as i64).unwrap_or(-1);
        let off = offset.unwrap_or(0) as i64;
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, bot_id, role, content, reply_to_id, attachments_json, card_json, reactions_json, request_id, created_at, thread_ref_json
                 FROM messages WHERE bot_id = ?1 ORDER BY created_at ASC, rowid ASC LIMIT ?2 OFFSET ?3",
            )
            .map_err(|e| e.to_string())?;
        let mut out: Vec<Message> = stmt
            .query_map(params![bot_id, lim, off], Self::row_to_message)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        if !out.is_empty() {
            let ids: Vec<String> = out.iter().map(|m| m.id.clone()).collect();
            let mut art_map = Self::load_artifacts_by_message_ids_conn(&conn, &ids)?;
            for msg in &mut out {
                if let Some(arts) = art_map.remove(&msg.id) {
                    msg.artifacts = arts;
                }
            }
        }
        Ok(out)
    }

    pub fn get_message(&self, id: &str) -> Result<Option<Message>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, bot_id, role, content, reply_to_id, attachments_json, card_json, reactions_json, request_id, created_at, thread_ref_json
                 FROM messages WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut msg = stmt
            .query_row(params![id], Self::row_to_message)
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(ref mut m) = msg {
            let mut art_map = Self::load_artifacts_by_message_ids_conn(&conn, &[m.id.clone()])?;
            if let Some(arts) = art_map.remove(&m.id) {
                m.artifacts = arts;
            }
        }
        Ok(msg)
    }

    pub fn update_message(&self, id: &str, content: &str) -> Result<Option<Message>, String> {
        let now = Utc::now().to_rfc3339();
        let preview: String = content
            .lines()
            .next()
            .unwrap_or("")
            .replace("**", "")
            .replace('`', "")
            .trim()
            .to_string();
        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            let bot_id: Option<String> = tx
                .query_row("SELECT bot_id FROM messages WHERE id = ?1", params![id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            let Some(bot_id) = bot_id else {
                return Ok(None);
            };
            tx.execute(
                "UPDATE messages SET content = ?1 WHERE id = ?2",
                params![content, id],
            )
            .map_err(|e| e.to_string())?;
            // If this is the latest message for the bot, refresh preview
            let latest_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM messages WHERE bot_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    params![bot_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if latest_id.as_deref() == Some(id) {
                tx.execute(
                    "UPDATE bots SET last_message_preview = ?1, updated_at = ?2 WHERE id = ?3",
                    params![preview, now, bot_id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        self.get_message(id)
    }

    pub fn replace_message_content(
        &self,
        id: &str,
        content: &str,
        thread_ref: Option<ThreadRef>,
    ) -> Result<Option<Message>, String> {
        let now = Utc::now().to_rfc3339();
        let preview: String = content
            .lines()
            .next()
            .unwrap_or("")
            .replace("**", "")
            .replace('`', "")
            .trim()
            .to_string();
        let thread_ref_json = thread_ref
            .as_ref()
            .map(|t| serde_json::to_string(t).unwrap_or_default());
        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            let bot_id: Option<String> = tx
                .query_row("SELECT bot_id FROM messages WHERE id = ?1", params![id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            let Some(bot_id) = bot_id else {
                return Ok(None);
            };
            tx.execute(
                "UPDATE messages SET content = ?1, thread_ref_json = ?2 WHERE id = ?3",
                params![content, thread_ref_json, id],
            )
            .map_err(|e| e.to_string())?;
            let latest_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM messages WHERE bot_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    params![bot_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if latest_id.as_deref() == Some(id) {
                tx.execute(
                    "UPDATE bots SET last_message_preview = ?1, updated_at = ?2 WHERE id = ?3",
                    params![preview, now, bot_id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        self.get_message(id)
    }

    pub fn clear_bot_messages(&self, bot_id: &str) -> Result<usize, String> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let n = tx
            .execute("DELETE FROM messages WHERE bot_id = ?1", params![bot_id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE bots SET last_message_preview = '', unread_count = 0, updated_at = ?1 WHERE id = ?2",
            params![now, bot_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn insert_message(
        &self,
        bot_id: &str,
        role: &str,
        content: &str,
        reply_to_id: Option<String>,
        attachments: Vec<Attachment>,
        card: Option<InteractiveCard>,
        increment_unread: bool,
    ) -> Result<Message, String> {
        self.insert_message_with_thread_ref(
            bot_id,
            role,
            content,
            reply_to_id,
            attachments,
            card,
            None,
            increment_unread,
        )
    }

    pub fn insert_message_with_thread_ref(
        &self,
        bot_id: &str,
        role: &str,
        content: &str,
        reply_to_id: Option<String>,
        attachments: Vec<Attachment>,
        card: Option<InteractiveCard>,
        thread_ref: Option<ThreadRef>,
        increment_unread: bool,
    ) -> Result<Message, String> {
        let id = format!("msg-{}", Uuid::new_v4());
        let request_id = format!("req_{}", &Uuid::new_v4().to_string()[..12]);
        let now = Utc::now().to_rfc3339();
        let att_json = serde_json::to_string(&attachments).map_err(|e| e.to_string())?;
        let card_json = card
            .as_ref()
            .map(|c| serde_json::to_string(c).unwrap_or_default());
        let thread_ref_json = thread_ref
            .as_ref()
            .map(|t| serde_json::to_string(t).unwrap_or_default());

        let preview = if !content.trim().is_empty() {
            content
                .lines()
                .next()
                .unwrap_or("")
                .replace("**", "")
                .replace('`', "")
                .trim()
                .to_string()
        } else if let Some(ref c) = card {
            c.question.clone()
        } else if !attachments.is_empty() {
            format!("Sent {}", attachments[0].original_name)
        } else {
            String::new()
        };

        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO messages (id, bot_id, role, content, reply_to_id, attachments_json, card_json, reactions_json, request_id, created_at, thread_ref_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '[]', ?8, ?9, ?10)",
                params![id, bot_id, role, content, reply_to_id, att_json, card_json, request_id, now, thread_ref_json],
            )
            .map_err(|e| e.to_string())?;

            if increment_unread {
                tx.execute(
                    "UPDATE bots SET last_message_preview=?1, last_message_at=?2, updated_at=?2, unread_count = unread_count + 1 WHERE id=?3",
                    params![preview, now, bot_id],
                )
                .map_err(|e| e.to_string())?;
            } else {
                tx.execute(
                    "UPDATE bots SET last_message_preview=?1, last_message_at=?2, updated_at=?2 WHERE id=?3",
                    params![preview, now, bot_id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }

        Ok(Message {
            id,
            bot_id: bot_id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            reply_to_id,
            attachments,
            card,
            reactions: Vec::new(),
            request_id,
            created_at: now,
            thread_ref,
            artifacts: Vec::new(),
        })
    }

    pub fn dismiss_open_cards(&self, bot_id: &str) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let updates: Vec<(String, String)> = {
            let mut stmt = tx
                .prepare("SELECT id, card_json FROM messages WHERE bot_id = ?1 AND card_json IS NOT NULL")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![bot_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(|e| e.to_string())?;
            let mut list = Vec::new();
            for row in rows {
                let (id, card_str) = row.map_err(|e| e.to_string())?;
                if let Ok(mut card) = serde_json::from_str::<InteractiveCard>(&card_str) {
                    if !card.dismissed && card.answered_index.is_none() {
                        card.dismissed = true;
                        card.options.retain(|o| !o.is_other);
                        let card_json = serde_json::to_string(&card).map_err(|e| e.to_string())?;
                        list.push((id, card_json));
                    }
                }
            }
            list
        };
        for (id, card_json) in updates {
            tx.execute(
                "UPDATE messages SET card_json = ?1 WHERE id = ?2",
                params![card_json, id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn answer_card(&self, message_id: &str, option_index: usize) -> Result<Option<(Message, String)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let row: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT bot_id, card_json FROM messages WHERE id = ?1",
                params![message_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let Some((bot_id, Some(card_str))) = row else {
            return Ok(None);
        };
        let mut card: InteractiveCard = serde_json::from_str(&card_str).map_err(|e| e.to_string())?;
        let label = card
            .options
            .get(option_index)
            .map(|o| o.label.clone())
            .unwrap_or_default();
        card.answered_index = Some(option_index);
        card.dismissed = true;
        card.options.retain(|o| !o.is_other);
        let new_json = serde_json::to_string(&card).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE messages SET card_json = ?1 WHERE id = ?2",
            params![new_json, message_id],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);

        let msgs = self.list_messages(&bot_id)?;
        let updated = msgs.into_iter().find(|m| m.id == message_id);
        Ok(updated.map(|m| (m, label)))
    }

    pub fn toggle_reaction(&self, message_id: &str, emoji: &str) -> Result<Option<Message>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT bot_id, reactions_json FROM messages WHERE id = ?1",
                params![message_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let Some((bot_id, react_str)) = row else {
            return Ok(None);
        };
        let mut reactions: Vec<Reaction> = serde_json::from_str(&react_str).unwrap_or_default();
        if let Some(pos) = reactions.iter().position(|r| r.emoji == emoji) {
            reactions.remove(pos);
        } else {
            reactions.push(Reaction {
                emoji: emoji.to_string(),
                count: 1,
            });
        }
        let new_json = serde_json::to_string(&reactions).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE messages SET reactions_json = ?1 WHERE id = ?2",
            params![new_json, message_id],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);

        let msgs = self.list_messages(&bot_id)?;
        Ok(msgs.into_iter().find(|m| m.id == message_id))
    }

    pub fn list_library(&self, bot_id: &str) -> Result<LibraryResponse, String> {
        let msgs = self.list_messages(bot_id)?;
        let mut private_files = Vec::new();
        let mut bot_files = Vec::new();
        for m in msgs.into_iter().rev() {
            for att in m.attachments {
                if att.source == "bot" {
                    bot_files.push(att);
                } else {
                    private_files.push(att);
                }
            }
        }
        Ok(LibraryResponse {
            private_files,
            bot_files,
        })
    }

    // Routines
    pub fn list_routines(&self, bot_id: &str) -> Result<Vec<Routine>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, last_run_at, created_at
                 FROM routines WHERE bot_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![bot_id], |r| {
                Ok(Routine {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    title: r.get(2)?,
                    schedule_label: r.get(3)?,
                    prompt: r.get(4)?,
                    enabled: r.get::<_, i64>(5)? != 0,
                    interval_minutes: r.get(6)?,
                    last_run_at: r.get(7)?,
                    created_at: r.get(8)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn list_all_enabled_routines(&self) -> Result<Vec<Routine>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, last_run_at, created_at
                 FROM routines WHERE enabled = 1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Routine {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    title: r.get(2)?,
                    schedule_label: r.get(3)?,
                    prompt: r.get(4)?,
                    enabled: r.get::<_, i64>(5)? != 0,
                    interval_minutes: r.get(6)?,
                    last_run_at: r.get(7)?,
                    created_at: r.get(8)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_routine(&self, id: &str) -> Result<Option<Routine>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, last_run_at, created_at
             FROM routines WHERE id = ?1",
            params![id],
            |r| {
                Ok(Routine {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    title: r.get(2)?,
                    schedule_label: r.get(3)?,
                    prompt: r.get(4)?,
                    enabled: r.get::<_, i64>(5)? != 0,
                    interval_minutes: r.get(6)?,
                    last_run_at: r.get(7)?,
                    created_at: r.get(8)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_routine(&self, bot_id: &str, req: CreateRoutineReq) -> Result<Routine, String> {
        let title = req.title.trim().to_string();
        if title.is_empty() {
            return Err("Routine title cannot be empty".to_string());
        }
        let prompt = req.prompt.trim().to_string();
        if prompt.is_empty() {
            return Err("Routine prompt cannot be empty".to_string());
        }
        let schedule_label = req.schedule_label.trim().to_string();
        let id = format!("rtn-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO routines (id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                bot_id,
                title,
                schedule_label,
                prompt,
                req.enabled as i64,
                req.interval_minutes,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);
        self.get_routine(&id)?.ok_or_else(|| "Routine not found".to_string())
    }

    pub fn update_routine(&self, id: &str, req: UpdateRoutineReq) -> Result<Option<Routine>, String> {
        let existing = match self.get_routine(id)? {
            Some(r) => r,
            None => return Ok(None),
        };
        let title = req.title.unwrap_or(existing.title);
        let schedule_label = req.schedule_label.unwrap_or(existing.schedule_label);
        let prompt = req.prompt.unwrap_or(existing.prompt);
        let enabled = req.enabled.unwrap_or(existing.enabled);
        let interval = req.interval_minutes.unwrap_or(existing.interval_minutes);
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE routines SET title=?1, schedule_label=?2, prompt=?3, enabled=?4, interval_minutes=?5 WHERE id=?6",
            params![title, schedule_label, prompt, enabled as i64, interval, id],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);
        self.get_routine(id)
    }

    pub fn mark_routine_ran(&self, id: &str) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE routines SET last_run_at = ?1 WHERE id = ?2",
            params![now, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_routine(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM routines WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // Skills
    pub fn list_skills(&self, bot_id: &str) -> Result<Vec<Skill>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, name, description, instructions, enabled, created_at
                 FROM skills WHERE bot_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![bot_id], |r| {
                Ok(Skill {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    name: r.get(2)?,
                    description: r.get(3)?,
                    instructions: r.get(4)?,
                    enabled: r.get::<_, i64>(5)? != 0,
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn create_skill(&self, bot_id: &str, req: CreateSkillReq) -> Result<Skill, String> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Skill name cannot be empty".to_string());
        }
        let id = format!("skl-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO skills (id, bot_id, name, description, instructions, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
            params![id, bot_id, name, req.description, req.instructions, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(Skill {
            id,
            bot_id: bot_id.to_string(),
            name,
            description: req.description,
            instructions: req.instructions,
            enabled: true,
            created_at: now,
        })
    }

    pub fn update_skill(&self, id: &str, req: UpdateSkillReq) -> Result<Option<Skill>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let existing: Option<Skill> = conn
            .query_row(
                "SELECT id, bot_id, name, description, instructions, enabled, created_at FROM skills WHERE id = ?1",
                params![id],
                |r| {
                    Ok(Skill {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        name: r.get(2)?,
                        description: r.get(3)?,
                        instructions: r.get(4)?,
                        enabled: r.get::<_, i64>(5)? != 0,
                        created_at: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let Some(s) = existing else {
            return Ok(None);
        };
        let name = req.name.unwrap_or(s.name);
        let description = req.description.unwrap_or(s.description);
        let instructions = req.instructions.unwrap_or(s.instructions);
        let enabled = req.enabled.unwrap_or(s.enabled);
        conn.execute(
            "UPDATE skills SET name=?1, description=?2, instructions=?3, enabled=?4 WHERE id=?5",
            params![name, description, instructions, enabled as i64, id],
        )
        .map_err(|e| e.to_string())?;

        Ok(Some(Skill {
            id: s.id,
            bot_id: s.bot_id,
            name,
            description,
            instructions,
            enabled,
            created_at: s.created_at,
        }))
    }

    pub fn delete_skill(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM skills WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn list_all_skills(&self) -> Result<Vec<WorkspaceSkill>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.bot_id, s.name, s.description, s.instructions, s.enabled, s.created_at, b.name
                 FROM skills s
                 INNER JOIN bots b ON b.id = s.bot_id
                 WHERE s.enabled = 1
                 ORDER BY LOWER(s.name) ASC, s.created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(WorkspaceSkill {
                    skill: Skill {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        name: r.get(2)?,
                        description: r.get(3)?,
                        instructions: r.get(4)?,
                        enabled: r.get::<_, i64>(5)? != 0,
                        created_at: r.get(6)?,
                    },
                    bot_name: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_skills_by_ids(&self, ids: &[String]) -> Result<Vec<Skill>, String> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for raw_id in ids {
            let id = raw_id.trim();
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            if let Some(skill) = conn
                .query_row(
                    "SELECT id, bot_id, name, description, instructions, enabled, created_at
                     FROM skills WHERE id = ?1",
                    params![id],
                    |r| {
                        Ok(Skill {
                            id: r.get(0)?,
                            bot_id: r.get(1)?,
                            name: r.get(2)?,
                            description: r.get(3)?,
                            instructions: r.get(4)?,
                            enabled: r.get::<_, i64>(5)? != 0,
                            created_at: r.get(6)?,
                        })
                    },
                )
                .optional()
                .map_err(|e| e.to_string())?
            {
                out.push(skill);
            }
        }
        Ok(out)
    }

    // Autonomous Bot Triggers & Job Runs
    fn local_bot_webhook_url(trigger_id: &str) -> String {
        let port: u16 = std::env::var("CLANKERS_PORT")
            .or_else(|_| std::env::var("PORT"))
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(47821);
        format!("http://127.0.0.1:{port}/api/webhooks/bot/{trigger_id}")
    }

    fn normalize_trigger_kind(kind: &str) -> Result<String, String> {
        let k = kind.trim().to_ascii_lowercase();
        match k.as_str() {
            "loop" | "webhook" | "query" => Ok(k),
            _ => Err("Trigger kind must be 'loop', 'webhook', or 'query'".to_string()),
        }
    }

    fn normalize_query_type(qt: Option<&str>) -> Result<Option<String>, String> {
        let Some(raw) = qt.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let low = raw.to_ascii_lowercase();
        match low.as_str() {
            "http" | "linear" | "shell" => Ok(Some(low)),
            _ => Err("query_type must be 'http', 'linear', or 'shell'".to_string()),
        }
    }

    fn row_to_bot_trigger(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotTrigger> {
        let id: String = r.get(0)?;
        let kind: String = r.get(3)?;
        let secret_col: Option<String> = r.get(7)?;
        let has_secret = secret_col
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let webhook_url = if kind == "webhook" {
            Some(Self::local_bot_webhook_url(&id))
        } else {
            None
        };
        let qcfg_raw: String = r.get(9)?;
        let query_config: serde_json::Value =
            serde_json::from_str(&qcfg_raw).unwrap_or_else(|_| serde_json::json!({}));
        Ok(BotTrigger {
            id,
            bot_id: r.get(1)?,
            name: r.get(2)?,
            kind,
            enabled: r.get::<_, i64>(4)? != 0,
            prompt_template: r.get(5)?,
            interval_minutes: r.get(6)?,
            has_secret,
            webhook_url,
            query_type: r.get(8)?,
            query_config,
            only_on_change: r.get::<_, i64>(10)? != 0,
            last_query_hash: r.get(11)?,
            last_run_at: r.get(12)?,
            created_at: r.get(13)?,
            updated_at: r.get(14)?,
        })
    }

    pub fn list_bot_triggers(&self, bot_id: &str) -> Result<Vec<BotTrigger>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, name, kind, enabled, prompt_template, interval_minutes,
                        webhook_secret, query_type, query_config_json, only_on_change,
                        last_query_hash, last_run_at, created_at, updated_at
                 FROM bot_triggers
                 WHERE bot_id = ?1
                 ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![bot_id.trim()], Self::row_to_bot_trigger)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn list_all_enabled_scheduled_triggers(&self) -> Result<Vec<BotTrigger>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, name, kind, enabled, prompt_template, interval_minutes,
                        webhook_secret, query_type, query_config_json, only_on_change,
                        last_query_hash, last_run_at, created_at, updated_at
                 FROM bot_triggers
                 WHERE enabled = 1 AND kind IN ('loop', 'query')
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_bot_trigger)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_bot_trigger(&self, trigger_id: &str) -> Result<Option<BotTrigger>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, bot_id, name, kind, enabled, prompt_template, interval_minutes,
                    webhook_secret, query_type, query_config_json, only_on_change,
                    last_query_hash, last_run_at, created_at, updated_at
             FROM bot_triggers
             WHERE id = ?1",
            params![trigger_id.trim()],
            Self::row_to_bot_trigger,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn get_bot_trigger_secret(&self, trigger_id: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw: Option<Option<String>> = conn
            .query_row(
                "SELECT webhook_secret FROM bot_triggers WHERE id = ?1",
                params![trigger_id.trim()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(Some(stored)) = raw else {
            return Ok(None);
        };
        if stored.trim().is_empty() {
            return Ok(None);
        }
        let plain = decrypt_secret(&self.secret_key, &stored)?;
        let trimmed = plain.trim().to_string();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(trimmed))
        }
    }

    pub fn create_bot_trigger(
        &self,
        bot_id: &str,
        req: CreateBotTriggerReq,
    ) -> Result<BotTrigger, String> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Trigger name cannot be empty".to_string());
        }
        let prompt_template = req.prompt_template.trim().to_string();
        if prompt_template.is_empty() {
            return Err("Prompt template cannot be empty".to_string());
        }
        let kind = Self::normalize_trigger_kind(&req.kind)?;
        let query_type = Self::normalize_query_type(req.query_type.as_deref())?;
        if kind == "query" && query_type.is_none() {
            return Err("query_type ('http', 'linear', or 'shell') is required for query triggers".to_string());
        }
        let interval_minutes = req.interval_minutes.max(1);
        let encrypted_secret = match req
            .webhook_secret
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(s) => Some(encrypt_secret(&self.secret_key, s)?),
            None => None,
        };
        let qcfg_val = req.query_config.unwrap_or_else(|| serde_json::json!({}));
        let qcfg_json = serde_json::to_string(&qcfg_val).unwrap_or_else(|_| "{}".to_string());

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let id = format!("trg-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO bot_triggers
                (id, bot_id, name, kind, enabled, prompt_template, interval_minutes, webhook_secret,
                 query_type, query_config_json, only_on_change, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                id,
                bot_id.trim(),
                name,
                kind,
                req.enabled as i64,
                prompt_template,
                interval_minutes,
                encrypted_secret,
                query_type,
                qcfg_json,
                req.only_on_change as i64,
                now
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.query_row(
            "SELECT id, bot_id, name, kind, enabled, prompt_template, interval_minutes,
                    webhook_secret, query_type, query_config_json, only_on_change,
                    last_query_hash, last_run_at, created_at, updated_at
             FROM bot_triggers WHERE id = ?1",
            params![id],
            Self::row_to_bot_trigger,
        )
        .map_err(|e| e.to_string())
    }

    pub fn update_bot_trigger(
        &self,
        trigger_id: &str,
        req: UpdateBotTriggerReq,
    ) -> Result<Option<BotTrigger>, String> {
        let Some(existing) = self.get_bot_trigger(trigger_id)? else {
            return Ok(None);
        };
        let name = match req.name {
            Some(n) => {
                let t = n.trim().to_string();
                if t.is_empty() {
                    return Err("Trigger name cannot be empty".to_string());
                }
                t
            }
            None => existing.name,
        };
        let kind = match req.kind {
            Some(k) => Self::normalize_trigger_kind(&k)?,
            None => existing.kind,
        };
        let enabled = req.enabled.unwrap_or(existing.enabled);
        let prompt_template = match req.prompt_template {
            Some(p) => {
                let t = p.trim().to_string();
                if t.is_empty() {
                    return Err("Prompt template cannot be empty".to_string());
                }
                t
            }
            None => existing.prompt_template,
        };
        let interval_minutes = req
            .interval_minutes
            .unwrap_or(existing.interval_minutes)
            .max(1);
        let query_type = match req.query_type {
            Some(qt_opt) => Self::normalize_query_type(qt_opt.as_deref())?,
            None => existing.query_type,
        };
        if kind == "query" && query_type.is_none() {
            return Err("query_type ('http', 'linear', or 'shell') is required for query triggers".to_string());
        }
        let qcfg_val = req.query_config.unwrap_or(existing.query_config);
        let qcfg_json = serde_json::to_string(&qcfg_val).unwrap_or_else(|_| "{}".to_string());
        let only_on_change = req.only_on_change.unwrap_or(existing.only_on_change);
        let now = Utc::now().to_rfc3339();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if let Some(secret_opt) = req.webhook_secret {
            let enc = match secret_opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(s) => Some(encrypt_secret(&self.secret_key, s)?),
                None => None,
            };
            conn.execute(
                "UPDATE bot_triggers
                 SET name=?1, kind=?2, enabled=?3, prompt_template=?4, interval_minutes=?5,
                     webhook_secret=?6, query_type=?7, query_config_json=?8, only_on_change=?9, updated_at=?10
                 WHERE id=?11",
                params![
                    name,
                    kind,
                    enabled as i64,
                    prompt_template,
                    interval_minutes,
                    enc,
                    query_type,
                    qcfg_json,
                    only_on_change as i64,
                    now,
                    trigger_id.trim()
                ],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE bot_triggers
                 SET name=?1, kind=?2, enabled=?3, prompt_template=?4, interval_minutes=?5,
                     query_type=?6, query_config_json=?7, only_on_change=?8, updated_at=?9
                 WHERE id=?10",
                params![
                    name,
                    kind,
                    enabled as i64,
                    prompt_template,
                    interval_minutes,
                    query_type,
                    qcfg_json,
                    only_on_change as i64,
                    now,
                    trigger_id.trim()
                ],
            )
            .map_err(|e| e.to_string())?;
        }

        conn.query_row(
            "SELECT id, bot_id, name, kind, enabled, prompt_template, interval_minutes,
                    webhook_secret, query_type, query_config_json, only_on_change,
                    last_query_hash, last_run_at, created_at, updated_at
             FROM bot_triggers WHERE id = ?1",
            params![trigger_id.trim()],
            Self::row_to_bot_trigger,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn delete_bot_trigger(&self, trigger_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM bot_triggers WHERE id = ?1", params![trigger_id.trim()])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn mark_bot_trigger_ran(
        &self,
        trigger_id: &str,
        last_query_hash: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        if let Some(hash) = last_query_hash {
            conn.execute(
                "UPDATE bot_triggers SET last_run_at = ?1, last_query_hash = ?2, updated_at = ?1 WHERE id = ?3",
                params![now, hash, trigger_id.trim()],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE bot_triggers SET last_run_at = ?1, updated_at = ?1 WHERE id = ?2",
                params![now, trigger_id.trim()],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn row_to_bot_job_run(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotJobRun> {
        Ok(BotJobRun {
            id: r.get(0)?,
            bot_id: r.get(1)?,
            trigger_id: r.get(2)?,
            trigger_name: r.get(3)?,
            trigger_kind: r.get(4)?,
            status: r.get(5)?,
            input_preview: r.get(6)?,
            output_preview: r.get(7)?,
            error: r.get(8)?,
            started_at: r.get(9)?,
            finished_at: r.get(10)?,
            duration_ms: r.get(11)?,
        })
    }

    pub fn create_bot_job_run(
        &self,
        bot_id: &str,
        trigger_id: Option<&str>,
        trigger_name: &str,
        trigger_kind: &str,
        input_preview: &str,
    ) -> Result<BotJobRun, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let id = format!("job-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let trimmed_in: String = input_preview.trim().chars().take(1200).collect();
        conn.execute(
            "INSERT INTO bot_job_runs
                (id, bot_id, trigger_id, trigger_name, trigger_kind, status, input_preview, output_preview, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6, '', ?7)",
            params![
                id,
                bot_id.trim(),
                trigger_id,
                trigger_name.trim(),
                trigger_kind.trim(),
                trimmed_in,
                now
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.query_row(
            "SELECT id, bot_id, trigger_id, trigger_name, trigger_kind, status,
                    input_preview, output_preview, error, started_at, finished_at, duration_ms
             FROM bot_job_runs WHERE id = ?1",
            params![id],
            Self::row_to_bot_job_run,
        )
        .map_err(|e| e.to_string())
    }

    pub fn finish_bot_job_run(
        &self,
        run_id: &str,
        status: &str,
        output_preview: &str,
        error: Option<&str>,
        duration_ms: i64,
    ) -> Result<Option<BotJobRun>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        let trimmed_out: String = output_preview.trim().chars().take(2400).collect();
        conn.execute(
            "UPDATE bot_job_runs
             SET status = ?2, output_preview = ?3, error = ?4, finished_at = ?5, duration_ms = ?6
             WHERE id = ?1",
            params![run_id.trim(), status, trimmed_out, error, now, duration_ms],
        )
        .map_err(|e| e.to_string())?;

        conn.query_row(
            "SELECT id, bot_id, trigger_id, trigger_name, trigger_kind, status,
                    input_preview, output_preview, error, started_at, finished_at, duration_ms
             FROM bot_job_runs WHERE id = ?1",
            params![run_id.trim()],
            Self::row_to_bot_job_run,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_bot_job_runs(&self, bot_id: &str, limit: usize) -> Result<Vec<BotJobRun>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let cap = limit.clamp(1, 100) as i64;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, trigger_id, trigger_name, trigger_kind, status,
                        input_preview, output_preview, error, started_at, finished_at, duration_ms
                 FROM bot_job_runs
                 WHERE bot_id = ?1
                 ORDER BY started_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![bot_id.trim(), cap], Self::row_to_bot_job_run)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    // Connectors
    fn row_to_connector(r: &rusqlite::Row<'_>) -> rusqlite::Result<Connector> {
        let creds: Option<String> = r.get(8)?;
        let has_credentials = creds
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        Ok(Connector {
            id: r.get(0)?,
            bot_id: r.get(1)?,
            app_id: r.get(2)?,
            name: r.get(3)?,
            subtitle: r.get(4)?,
            category: r.get(5)?,
            icon_key: r.get(6)?,
            connected: r.get::<_, i64>(7)? != 0,
            has_credentials,
        })
    }

    pub fn list_connectors(&self, bot_id: Option<&str>) -> Result<Vec<Connector>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        if let Some(bid) = bot_id {
            let mut stmt = conn
                .prepare("SELECT id, bot_id, app_id, name, subtitle, category, icon_key, connected, credentials FROM connectors WHERE bot_id = ?1")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![bid], Self::row_to_connector)
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        } else {
            let mut stmt = conn
                .prepare("SELECT id, bot_id, app_id, name, subtitle, category, icon_key, connected, credentials FROM connectors WHERE bot_id IS NULL")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], Self::row_to_connector)
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        }
        Ok(out)
    }

    pub fn toggle_connector(&self, id: &str) -> Result<Option<Connector>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let existing: Option<Connector> = conn
            .query_row(
                "SELECT id, bot_id, app_id, name, subtitle, category, icon_key, connected, credentials FROM connectors WHERE id = ?1",
                params![id],
                Self::row_to_connector,
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let Some(mut c) = existing else {
            return Ok(None);
        };
        c.connected = !c.connected;
        conn.execute(
            "UPDATE connectors SET connected = ?1 WHERE id = ?2",
            params![c.connected as i64, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(c))
    }

    pub fn add_bot_connector(&self, bot_id: &str, req: AddBotConnectorReq) -> Result<Connector, String> {
        let app_id = req.app_id.trim().to_string();
        if app_id.is_empty() {
            return Err("Connector app_id cannot be empty".to_string());
        }
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Connector name cannot be empty".to_string());
        }
        let id = format!("bconn-{}", Uuid::new_v4());
        let icon_key = if req.icon_key.trim().is_empty() {
            app_id.clone()
        } else {
            req.icon_key
        };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO connectors (id, bot_id, app_id, name, subtitle, category, icon_key, connected, credentials)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, NULL)",
            params![id, bot_id, app_id, name, req.subtitle, req.category, icon_key],
        )
        .map_err(|e| e.to_string())?;
        Ok(Connector {
            id,
            bot_id: Some(bot_id.to_string()),
            app_id,
            name,
            subtitle: req.subtitle,
            category: req.category,
            icon_key,
            connected: true,
            has_credentials: false,
        })
    }

    pub fn update_connector_credentials(
        &self,
        id: &str,
        token: Option<String>,
        config_json: Option<String>,
    ) -> Result<Option<Connector>, String> {
        let token_clean = token.and_then(|t| {
            let tr = t.trim().to_string();
            if tr.is_empty() { None } else { Some(tr) }
        });
        let config_clean = config_json.and_then(|c| {
            let tr = c.trim().to_string();
            if tr.is_empty() { None } else { Some(tr) }
        });

        let encrypted: Option<String> = if token_clean.is_none() && config_clean.is_none() {
            None
        } else {
            let payload = serde_json::json!({
                "token": token_clean,
                "config_json": config_clean,
            })
            .to_string();
            Some(encrypt_secret(&self.secret_key, &payload)?)
        };

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute(
                "UPDATE connectors SET credentials = ?1, connected = CASE WHEN ?1 IS NOT NULL THEN 1 ELSE connected END WHERE id = ?2",
                params![encrypted, id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(None);
        }
        conn.query_row(
            "SELECT id, bot_id, app_id, name, subtitle, category, icon_key, connected, credentials FROM connectors WHERE id = ?1",
            params![id],
            Self::row_to_connector,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn delete_connector(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM connectors WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn get_connector_token(&self, id_or_app_id: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw_opt: Option<Option<String>> = conn
            .query_row(
                "SELECT credentials FROM connectors
                 WHERE id = ?1 OR (app_id = ?1 AND bot_id IS NULL)
                 ORDER BY CASE WHEN id = ?1 THEN 0 ELSE 1 END
                 LIMIT 1",
                params![id_or_app_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(Some(stored)) = raw_opt else {
            return Ok(None);
        };
        if stored.trim().is_empty() {
            return Ok(None);
        }
        let decrypted = decrypt_secret(&self.secret_key, &stored)?;
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&decrypted) {
            let tok = val
                .get("token")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            return Ok(tok);
        }
        let trimmed = decrypted.trim();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(trimmed.to_string()))
        }
    }

    // Vault
    pub fn list_vault(&self, bot_id: Option<&str>) -> Result<Vec<VaultEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        if let Some(bid) = bot_id {
            let mut stmt = conn
                .prepare("SELECT id, bot_id, label, url, username, password, created_at FROM vault_entries WHERE bot_id = ?1 ORDER BY created_at DESC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![bid], |r| {
                    Ok(VaultEntry {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        label: r.get(2)?,
                        url: r.get(3)?,
                        username: r.get(4)?,
                        password: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                raw.push(r.map_err(|e| e.to_string())?);
            }
        } else {
            let mut stmt = conn
                .prepare("SELECT id, bot_id, label, url, username, password, created_at FROM vault_entries ORDER BY created_at DESC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(VaultEntry {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        label: r.get(2)?,
                        url: r.get(3)?,
                        username: r.get(4)?,
                        password: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                raw.push(r.map_err(|e| e.to_string())?);
            }
        }
        let mut out = Vec::with_capacity(raw.len());
        for mut entry in raw {
            entry.password = decrypt_secret(&self.secret_key, &entry.password)?;
            out.push(entry);
        }
        Ok(out)
    }

    pub fn create_vault(&self, req: CreateVaultReq) -> Result<VaultEntry, String> {
        let label = req.label.trim().to_string();
        if label.is_empty() {
            return Err("Vault label cannot be empty".to_string());
        }
        let username = req.username.trim().to_string();
        if username.is_empty() {
            return Err("Vault username cannot be empty".to_string());
        }
        let id = format!("vlt-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let enc_password = encrypt_secret(&self.secret_key, &req.password)?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO vault_entries (id, bot_id, label, url, username, password, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, req.bot_id, label, req.url, username, enc_password, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(VaultEntry {
            id,
            bot_id: req.bot_id,
            label,
            url: req.url,
            username,
            password: req.password,
            created_at: now,
        })
    }

    pub fn update_vault(&self, id: &str, req: PatchVaultReq) -> Result<Option<VaultEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let existing: Option<VaultEntry> = conn
            .query_row(
                "SELECT id, bot_id, label, url, username, password, created_at FROM vault_entries WHERE id = ?1",
                params![id],
                |r| {
                    Ok(VaultEntry {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        label: r.get(2)?,
                        url: r.get(3)?,
                        username: r.get(4)?,
                        password: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let Some(mut entry) = existing else {
            return Ok(None);
        };
        entry.password = decrypt_secret(&self.secret_key, &entry.password)?;
        if let Some(label) = req.label {
            entry.label = label;
        }
        if let Some(url) = req.url {
            entry.url = url;
        }
        if let Some(username) = req.username {
            entry.username = username;
        }
        if let Some(password) = req.password {
            entry.password = password;
        }
        let enc_password = encrypt_secret(&self.secret_key, &entry.password)?;
        conn.execute(
            "UPDATE vault_entries SET label=?1, url=?2, username=?3, password=?4 WHERE id=?5",
            params![entry.label, entry.url, entry.username, enc_password, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(entry))
    }

    pub fn delete_vault(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM vault_entries WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // Settings
    pub fn get_settings(&self) -> Result<AppSettings, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let val: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let mut settings: AppSettings = match val {
            Some(s) => match serde_json::from_str(&s) {
                Ok(parsed) => parsed,
                Err(e) => {
                    eprintln!("Warning: corrupt settings JSON in database, using defaults: {e}");
                    AppSettings::default()
                }
            },
            None => AppSettings::default(),
        };

        settings.antigravity_permission_mode =
            normalize_antigravity_permission_mode(&settings.antigravity_permission_mode);
        settings.claude_permission_mode =
            normalize_claude_permission_mode(&settings.claude_permission_mode);
        settings.cloud_computer_provider =
            normalize_cloud_computer_provider(&settings.cloud_computer_provider);
        if settings.cloud_auto_sleep_mins < 0 {
            settings.cloud_auto_sleep_mins = 0;
        }
        if !settings.cloud_monthly_budget_usd.is_finite() || settings.cloud_monthly_budget_usd < 0.0 {
            settings.cloud_monthly_budget_usd = default_cloud_monthly_budget_usd();
        }
        if settings.gemini_teach_model.trim().is_empty() {
            settings.gemini_teach_model = default_gemini_teach_model();
        }

        // Compute rolling 7-day messages_sent & weekly_usage_pct from messages + thread_messages
        let cutoff = (Utc::now() - Duration::days(7)).to_rfc3339();
        let dm_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE role = 'user' AND created_at >= ?1",
                params![cutoff],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let thread_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM thread_messages WHERE sender_type = 'user' AND created_at >= ?1",
                params![cutoff],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let total_sent = dm_count + thread_count;
        settings.messages_sent = total_sent;
        settings.weekly_usage_pct = if total_sent == 0 {
            0
        } else {
            ((total_sent as f64 / 400.0) * 100.0).ceil().clamp(1.0, 100.0) as i64
        };

        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('app', ?1)",
            params![json],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn patch_settings(&self, req: PatchSettingsReq) -> Result<AppSettings, String> {
        let mut s = self.get_settings()?;
        if let Some(v) = req.user_name {
            s.user_name = v;
        }
        if let Some(v) = req.user_email {
            s.user_email = v;
        }
        if let Some(v) = req.user_initials {
            s.user_initials = v;
        }
        if let Some(v) = req.theme {
            s.theme = v;
        }
        if let Some(v) = req.accent {
            s.accent = v;
        }
        if let Some(v) = req.language {
            s.language = v;
        }
        if let Some(v) = req.spellcheck {
            s.spellcheck = v;
        }
        if let Some(v) = req.send_with_cmd_enter {
            s.send_with_cmd_enter = v;
        }
        if let Some(v) = req.microphone {
            s.microphone = v;
        }
        if let Some(v) = req.hardware_acceleration {
            s.hardware_acceleration = v;
        }
        if let Some(v) = req.execution_mode {
            s.execution_mode = v;
        }
        if let Some(v) = req.route_traffic {
            s.route_traffic = v;
        }
        if let Some(v) = req.read_texts {
            s.read_texts = v;
        }
        if let Some(v) = req.send_texts {
            s.send_texts = v;
        }
        if let Some(v) = req.antigravity_cli_path {
            s.antigravity_cli_path = v;
        }
        if let Some(v) = req.antigravity_model {
            s.antigravity_model = v;
        }
        if let Some(v) = req.antigravity_agent {
            s.antigravity_agent = v.trim().to_string();
        }
        if let Some(v) = req.antigravity_minimal_customizations {
            s.antigravity_minimal_customizations = v;
        }
        if let Some(v) = req.antigravity_working_dir {
            s.antigravity_working_dir = v;
        }
        if let Some(v) = req.antigravity_permission_mode {
            s.antigravity_permission_mode = normalize_antigravity_permission_mode(&v);
        }
        if let Some(v) = req.claude_cli_path {
            s.claude_cli_path = v.trim().to_string();
        }
        if let Some(v) = req.claude_model {
            s.claude_model = v.trim().to_string();
        }
        if let Some(v) = req.claude_permission_mode {
            s.claude_permission_mode = normalize_claude_permission_mode(&v);
        }
        if let Some(v) = req.claude_minimal_mode {
            s.claude_minimal_mode = v;
        }
        if let Some(v) = req.cloud_computer_provider {
            s.cloud_computer_provider = normalize_cloud_computer_provider(&v);
        }
        if let Some(v) = req.cloud_computer_url {
            s.cloud_computer_url = v.trim().trim_end_matches('/').to_string();
        }
        if let Some(v) = req.cloud_computer_token {
            s.cloud_computer_token = v.trim().to_string();
        }
        if let Some(v) = req.cloud_gcp_project {
            s.cloud_gcp_project = v.trim().to_string();
        }
        if let Some(v) = req.cloud_gcp_zone {
            let trimmed = v.trim();
            s.cloud_gcp_zone = if trimmed.is_empty() {
                default_cloud_gcp_zone()
            } else {
                trimmed.to_string()
            };
        }
        if let Some(v) = req.cloud_gcp_instance {
            let trimmed = v.trim();
            s.cloud_gcp_instance = if trimmed.is_empty() {
                default_cloud_gcp_instance()
            } else {
                trimmed.to_string()
            };
        }
        if let Some(v) = req.cloud_gcp_machine_type {
            let trimmed = v.trim();
            s.cloud_gcp_machine_type = if trimmed.is_empty() {
                default_cloud_gcp_machine_type()
            } else {
                trimmed.to_string()
            };
        }
        if let Some(v) = req.cloud_auto_sleep_mins {
            s.cloud_auto_sleep_mins = v.clamp(0, 1440);
        }
        if let Some(v) = req.cloud_monthly_budget_usd {
            if v.is_finite() && v >= 0.0 {
                s.cloud_monthly_budget_usd = v;
            }
        }
        if let Some(v) = req.gemini_api_key {
            s.gemini_api_key = v.trim().to_string();
        }
        if let Some(v) = req.gemini_teach_model {
            let trimmed = v.trim();
            s.gemini_teach_model = if trimmed.is_empty() {
                default_gemini_teach_model()
            } else {
                trimmed.to_string()
            };
        }
        self.save_settings(&s)?;
        Ok(s)
    }

    // ========================================================================
    // Threads CRUD
    // ========================================================================

    fn list_thread_participants_conn(
        conn: &Connection,
        thread_id: &str,
    ) -> Result<Vec<ThreadParticipant>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT tp.bot_id, b.name, b.shape, b.color, b.role, b.provider, tp.is_lead, tp.joined_at
                 FROM thread_participants tp
                 JOIN bots b ON b.id = tp.bot_id
                 WHERE tp.thread_id = ?1
                 ORDER BY tp.is_lead DESC, tp.joined_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![thread_id], |r| {
                Ok(ThreadParticipant {
                    bot_id: r.get(0)?,
                    name: r.get(1)?,
                    shape: r.get(2)?,
                    color: r.get(3)?,
                    role: r
                        .get::<_, Option<String>>(4)?
                        .unwrap_or_else(|| "specialist".to_string()),
                    provider: r.get(5)?,
                    is_lead: r.get::<_, i64>(6)? != 0,
                    joined_at: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    fn row_to_thread(r: &rusqlite::Row<'_>) -> rusqlite::Result<Thread> {
        let parent_thread_id: Option<String> = r.get(13)?;
        let decision_id: Option<String> = r.get(17)?;
        let execution_mode = "orchestrated".to_string();
        let workflow_json: Option<String> = r.get(22)?;
        let workflow = workflow_json
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| serde_json::from_str::<ThreadWorkflow>(s).ok());
        Ok(Thread {
            id: r.get(0)?,
            title: r.get(1)?,
            slug: r.get(2)?,
            topic: r.get(3)?,
            status: r.get(4)?,
            created_by_bot_id: r.get(5)?,
            origin_message_id: r.get(6)?,
            pinned: r.get::<_, i64>(7)? != 0,
            unread_count: r.get(8)?,
            last_message_preview: r.get(9)?,
            last_message_at: r.get(10)?,
            created_at: r.get(11)?,
            updated_at: r.get(12)?,
            participants: Vec::new(),
            parent_thread_id,
            parent_message_id: r.get(14)?,
            side_thread_count: r.get(15)?,
            message_count: r.get(16)?,
            decision_id,
            decision_count: r.get(18)?,
            open_decision_count: r.get(19)?,
            execution_mode,
            acp_working_dir: r.get(21)?,
            worktree_branch: r.get(23)?,
            worktree_base_repo: r.get(24)?,
            workflow,
            projects: Vec::new(),
            linear_issue_id: r.get(25)?,
            linear_issue_identifier: r.get(26)?,
            linear_issue_url: r.get(27)?,
            linear_team_id: r.get(28)?,
            linear_project_id: r.get(29)?,
        })
    }

    pub fn set_thread_linear_link(
        &self,
        thread_id: &str,
        issue_id: &str,
        identifier: &str,
        url: Option<&str>,
        team_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Result<Option<Thread>, String> {
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let n = conn
                .execute(
                    "UPDATE threads
                     SET linear_issue_id = ?1,
                         linear_issue_identifier = ?2,
                         linear_issue_url = ?3,
                         linear_team_id = ?4,
                         linear_project_id = ?5,
                         updated_at = ?6
                     WHERE id = ?7",
                    params![issue_id, identifier, url, team_id, project_id, now, thread_id],
                )
                .map_err(|e| e.to_string())?;
            if n == 0 {
                return Ok(None);
            }
        }
        self.get_thread(thread_id)
    }

    pub fn find_thread_by_linear_issue(&self, linear_issue_id: &str) -> Result<Option<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = format!(
            "{THREAD_SELECT_PREFIX} WHERE t.linear_issue_id = ?1 AND t.parent_thread_id IS NULL ORDER BY t.updated_at DESC LIMIT 1"
        );
        let mut thread = conn
            .query_row(&sql, params![linear_issue_id], Self::row_to_thread)
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(ref mut t) = thread {
            Self::hydrate_threads_conn(&conn, std::slice::from_mut(t))?;
        }
        Ok(thread)
    }

    pub fn list_threads_with_linear_issues(&self) -> Result<Vec<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = format!(
            "{THREAD_SELECT_PREFIX} WHERE t.linear_issue_id IS NOT NULL AND t.parent_thread_id IS NULL AND t.status != 'archived' ORDER BY t.updated_at DESC"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_thread)
            .map_err(|e| e.to_string())?;
        let mut threads = Vec::new();
        for r in rows {
            threads.push(r.map_err(|e| e.to_string())?);
        }
        Self::hydrate_threads_conn(&conn, &mut threads)?;
        Ok(threads)
    }

    fn row_to_linear_repo_mapping(r: &rusqlite::Row<'_>) -> rusqlite::Result<LinearRepoMapping> {
        Ok(LinearRepoMapping {
            id: r.get(0)?,
            linear_scope_type: r.get(1)?,
            linear_scope_id: r.get(2)?,
            linear_scope_name: r.get(3)?,
            project_id: r.get(4)?,
            repo_path: r.get(5)?,
            clankers_team_id: r.get(6)?,
            default_model: r
                .get::<_, Option<String>>(7)?
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "neon".to_string()),
            auto_sync_status: r.get::<_, i64>(8)? != 0,
            created_at: r.get(9)?,
            updated_at: r.get(10)?,
        })
    }

    pub fn list_linear_repo_mappings(&self) -> Result<Vec<LinearRepoMapping>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, linear_scope_type, linear_scope_id, linear_scope_name, project_id, repo_path,
                        clankers_team_id, default_model, auto_sync_status, created_at, updated_at
                 FROM linear_repo_mappings
                 ORDER BY linear_scope_type ASC, linear_scope_name ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_linear_repo_mapping)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn upsert_linear_repo_mapping(
        &self,
        req: UpsertLinearRepoMappingReq,
    ) -> Result<LinearRepoMapping, String> {
        let scope_type = match req.linear_scope_type.trim().to_ascii_lowercase().as_str() {
            "project" => "project".to_string(),
            "team" => "team".to_string(),
            other => return Err(format!("Invalid linear_scope_type '{other}' (expected 'team' or 'project')")),
        };
        let scope_id = req.linear_scope_id.trim().to_string();
        if scope_id.is_empty() {
            return Err("linear_scope_id cannot be empty".to_string());
        }
        let scope_name = req.linear_scope_name.trim().to_string();
        let default_model = match req.default_model.trim().to_ascii_lowercase().as_str() {
            "hydrogen" => "hydrogen".to_string(),
            "" | "neon" => "neon".to_string(),
            other => other.to_string(),
        };
        let now = Utc::now().to_rfc3339();
        let id = format!("lmap-{}", Uuid::new_v4());
        let project_id = req
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let clankers_team_id = req
            .clankers_team_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut repo_path = req.repo_path.trim().to_string();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if repo_path.is_empty() {
            if let Some(ref pid) = project_id {
                if let Ok(Some(p)) = conn
                    .query_row("SELECT path FROM projects WHERE id = ?1", params![pid], |r| {
                        r.get::<_, String>(0)
                    })
                    .optional()
                {
                    repo_path = p;
                }
            }
        }

        conn.execute(
            "INSERT INTO linear_repo_mappings
                (id, linear_scope_type, linear_scope_id, linear_scope_name, project_id, repo_path,
                 clankers_team_id, default_model, auto_sync_status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
             ON CONFLICT(linear_scope_type, linear_scope_id) DO UPDATE SET
                linear_scope_name = CASE WHEN excluded.linear_scope_name != '' THEN excluded.linear_scope_name ELSE linear_repo_mappings.linear_scope_name END,
                project_id = excluded.project_id,
                repo_path = excluded.repo_path,
                clankers_team_id = excluded.clankers_team_id,
                default_model = excluded.default_model,
                auto_sync_status = excluded.auto_sync_status,
                updated_at = excluded.updated_at",
            params![
                id,
                scope_type,
                scope_id,
                scope_name,
                project_id,
                repo_path,
                clankers_team_id,
                default_model,
                if req.auto_sync_status { 1i64 } else { 0i64 },
                now,
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.query_row(
            "SELECT id, linear_scope_type, linear_scope_id, linear_scope_name, project_id, repo_path,
                    clankers_team_id, default_model, auto_sync_status, created_at, updated_at
             FROM linear_repo_mappings
             WHERE linear_scope_type = ?1 AND linear_scope_id = ?2",
            params![scope_type, scope_id],
            Self::row_to_linear_repo_mapping,
        )
        .map_err(|e| e.to_string())
    }

    pub fn delete_linear_repo_mapping(
        &self,
        scope_type: &str,
        scope_id: &str,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute(
                "DELETE FROM linear_repo_mappings WHERE linear_scope_type = ?1 AND linear_scope_id = ?2",
                params![scope_type.trim().to_ascii_lowercase(), scope_id.trim()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn resolve_linear_repo_mapping(
        &self,
        project_id: Option<&str>,
        team_id: Option<&str>,
    ) -> Result<Option<LinearRepoMapping>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(m) = conn
                .query_row(
                    "SELECT id, linear_scope_type, linear_scope_id, linear_scope_name, project_id, repo_path,
                            clankers_team_id, default_model, auto_sync_status, created_at, updated_at
                     FROM linear_repo_mappings
                     WHERE linear_scope_type = 'project' AND linear_scope_id = ?1",
                    params![pid],
                    Self::row_to_linear_repo_mapping,
                )
                .optional()
                .map_err(|e| e.to_string())?
            {
                return Ok(Some(m));
            }
        }
        if let Some(tid) = team_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(m) = conn
                .query_row(
                    "SELECT id, linear_scope_type, linear_scope_id, linear_scope_name, project_id, repo_path,
                            clankers_team_id, default_model, auto_sync_status, created_at, updated_at
                     FROM linear_repo_mappings
                     WHERE linear_scope_type = 'team' AND linear_scope_id = ?1",
                    params![tid],
                    Self::row_to_linear_repo_mapping,
                )
                .optional()
                .map_err(|e| e.to_string())?
            {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }

    fn row_to_linear_awaiting_input(r: &rusqlite::Row<'_>) -> rusqlite::Result<LinearAwaitingInput> {
        let mentioned_raw: String = r.get(6)?;
        Ok(LinearAwaitingInput {
            id: r.get(0)?,
            thread_id: r.get(1)?,
            linear_issue_id: r.get(2)?,
            linear_issue_identifier: r.get(3)?,
            question_comment_id: r.get(4)?,
            question_body: r.get(5)?,
            mentioned_users: parse_json_vec(&mentioned_raw),
            status: r.get(7)?,
            response_comment_id: r.get(8)?,
            response_author: r.get(9)?,
            response_body: r.get(10)?,
            created_at: r.get(11)?,
            answered_at: r.get(12)?,
        })
    }

    pub fn create_linear_awaiting_input(
        &self,
        thread_id: &str,
        linear_issue_id: &str,
        linear_issue_identifier: &str,
        question_comment_id: Option<&str>,
        question_body: &str,
        mentioned_users: Vec<String>,
    ) -> Result<LinearAwaitingInput, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let id = format!("law-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let mentioned_json =
            serde_json::to_string(&mentioned_users).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "INSERT INTO linear_awaiting_inputs
                (id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id, question_body, mentioned_users_json, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'waiting', ?8)",
            params![
                id,
                thread_id.trim(),
                linear_issue_id.trim(),
                linear_issue_identifier.trim(),
                question_comment_id.map(str::trim).filter(|s| !s.is_empty()),
                question_body.trim(),
                mentioned_json,
                now
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.query_row(
            "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                    question_body, mentioned_users_json, status, response_comment_id,
                    response_author, response_body, created_at, answered_at
             FROM linear_awaiting_inputs WHERE id = ?1",
            params![id],
            Self::row_to_linear_awaiting_input,
        )
        .map_err(|e| e.to_string())
    }

    pub fn get_linear_awaiting_input(
        &self,
        id: &str,
    ) -> Result<Option<LinearAwaitingInput>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                    question_body, mentioned_users_json, status, response_comment_id,
                    response_author, response_body, created_at, answered_at
             FROM linear_awaiting_inputs WHERE id = ?1",
            params![id.trim()],
            Self::row_to_linear_awaiting_input,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_linear_awaiting_inputs(
        &self,
        thread_id: Option<&str>,
        status: Option<&str>,
    ) -> Result<Vec<LinearAwaitingInput>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tid = thread_id.map(str::trim).filter(|s| !s.is_empty());
        let st = status.map(str::trim).filter(|s| !s.is_empty());
        let mut out = Vec::new();
        match (tid, st) {
            (Some(t), Some(s)) => {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                                question_body, mentioned_users_json, status, response_comment_id,
                                response_author, response_body, created_at, answered_at
                         FROM linear_awaiting_inputs
                         WHERE thread_id = ?1 AND status = ?2
                         ORDER BY created_at DESC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![t, s], Self::row_to_linear_awaiting_input)
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    out.push(r.map_err(|e| e.to_string())?);
                }
            }
            (Some(t), None) => {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                                question_body, mentioned_users_json, status, response_comment_id,
                                response_author, response_body, created_at, answered_at
                         FROM linear_awaiting_inputs
                         WHERE thread_id = ?1
                         ORDER BY created_at DESC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![t], Self::row_to_linear_awaiting_input)
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    out.push(r.map_err(|e| e.to_string())?);
                }
            }
            (None, Some(s)) => {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                                question_body, mentioned_users_json, status, response_comment_id,
                                response_author, response_body, created_at, answered_at
                         FROM linear_awaiting_inputs
                         WHERE status = ?1
                         ORDER BY created_at DESC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![s], Self::row_to_linear_awaiting_input)
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    out.push(r.map_err(|e| e.to_string())?);
                }
            }
            (None, None) => {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                                question_body, mentioned_users_json, status, response_comment_id,
                                response_author, response_body, created_at, answered_at
                         FROM linear_awaiting_inputs
                         ORDER BY created_at DESC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], Self::row_to_linear_awaiting_input)
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    out.push(r.map_err(|e| e.to_string())?);
                }
            }
        }
        Ok(out)
    }

    pub fn find_waiting_inputs_for_issue(
        &self,
        linear_issue_id: &str,
    ) -> Result<Vec<LinearAwaitingInput>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                        question_body, mentioned_users_json, status, response_comment_id,
                        response_author, response_body, created_at, answered_at
                 FROM linear_awaiting_inputs
                 WHERE linear_issue_id = ?1 AND status = 'waiting'
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(
                params![linear_issue_id.trim()],
                Self::row_to_linear_awaiting_input,
            )
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    /// Atomically transitions a `waiting` entry to `answered`.
    /// Returns `Ok(None)` if the entry was already answered or cancelled (prevents double-triggering
    /// between incoming webhooks and the background polling fallback).
    pub fn mark_linear_awaiting_answered(
        &self,
        id: &str,
        response_comment_id: Option<&str>,
        response_author: Option<&str>,
        response_body: &str,
    ) -> Result<Option<LinearAwaitingInput>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        let updated = conn
            .execute(
                "UPDATE linear_awaiting_inputs
                 SET status = 'answered',
                     response_comment_id = ?2,
                     response_author = ?3,
                     response_body = ?4,
                     answered_at = ?5
                 WHERE id = ?1 AND status = 'waiting'",
                params![
                    id.trim(),
                    response_comment_id.map(str::trim).filter(|s| !s.is_empty()),
                    response_author.map(str::trim).filter(|s| !s.is_empty()),
                    response_body.trim(),
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
        if updated == 0 {
            return Ok(None);
        }
        conn.query_row(
            "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                    question_body, mentioned_users_json, status, response_comment_id,
                    response_author, response_body, created_at, answered_at
             FROM linear_awaiting_inputs WHERE id = ?1",
            params![id.trim()],
            Self::row_to_linear_awaiting_input,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn cancel_linear_awaiting_input(
        &self,
        id: &str,
    ) -> Result<Option<LinearAwaitingInput>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let updated = conn
            .execute(
                "UPDATE linear_awaiting_inputs
                 SET status = 'cancelled'
                 WHERE id = ?1 AND status = 'waiting'",
                params![id.trim()],
            )
            .map_err(|e| e.to_string())?;
        if updated == 0 {
            return conn
                .query_row(
                    "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                            question_body, mentioned_users_json, status, response_comment_id,
                            response_author, response_body, created_at, answered_at
                     FROM linear_awaiting_inputs WHERE id = ?1",
                    params![id.trim()],
                    Self::row_to_linear_awaiting_input,
                )
                .optional()
                .map_err(|e| e.to_string());
        }
        conn.query_row(
            "SELECT id, thread_id, linear_issue_id, linear_issue_identifier, question_comment_id,
                    question_body, mentioned_users_json, status, response_comment_id,
                    response_author, response_body, created_at, answered_at
             FROM linear_awaiting_inputs WHERE id = ?1",
            params![id.trim()],
            Self::row_to_linear_awaiting_input,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn get_linear_webhook_secret(&self) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'linear_webhook_secret'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(stored_json) = raw else {
            return Ok(None);
        };
        let stored_str: String = serde_json::from_str(&stored_json).unwrap_or(stored_json);
        let dec = decrypt_secret(&self.secret_key, &stored_str)?;
        let trimmed = dec.trim().to_string();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(trimmed))
        }
    }

    pub fn set_linear_webhook_secret(&self, secret: Option<&str>) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        match secret.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => {
                let enc = encrypt_secret(&self.secret_key, s)?;
                let val_json = serde_json::to_string(&enc).map_err(|e| e.to_string())?;
                conn.execute(
                    "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('linear_webhook_secret', ?1)",
                    params![val_json],
                )
                .map_err(|e| e.to_string())?;
            }
            None => {
                conn.execute("DELETE FROM settings WHERE key = 'linear_webhook_secret'", [])
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    fn hydrate_threads_conn(conn: &Connection, threads: &mut [Thread]) -> Result<(), String> {
        if threads.is_empty() {
            return Ok(());
        }
        if threads.len() == 1 {
            threads[0].participants = Self::list_thread_participants_conn(conn, &threads[0].id)?;
            threads[0].projects = Self::list_thread_projects_conn(conn, &threads[0].id)?;
            return Ok(());
        }
        let wanted: std::collections::HashSet<&str> =
            threads.iter().map(|t| t.id.as_str()).collect();

        let mut p_map: std::collections::HashMap<String, Vec<ThreadParticipant>> =
            std::collections::HashMap::with_capacity(threads.len());
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT tp.thread_id, tp.bot_id, b.name, b.shape, b.color, b.role, b.provider, tp.is_lead, tp.joined_at
                     FROM thread_participants tp
                     JOIN bots b ON b.id = tp.bot_id
                     ORDER BY tp.is_lead DESC, tp.joined_at ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        ThreadParticipant {
                            bot_id: r.get(1)?,
                            name: r.get(2)?,
                            shape: r.get(3)?,
                            color: r.get(4)?,
                            role: r
                                .get::<_, Option<String>>(5)?
                                .unwrap_or_else(|| "specialist".to_string()),
                            provider: r.get(6)?,
                            is_lead: r.get::<_, i64>(7)? != 0,
                            joined_at: r.get(8)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (tid, part) = r.map_err(|e| e.to_string())?;
                if wanted.contains(tid.as_str()) {
                    p_map.entry(tid).or_default().push(part);
                }
            }
        }

        let mut proj_map: std::collections::HashMap<String, Vec<Project>> =
            std::collections::HashMap::with_capacity(threads.len());
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT tp.thread_id, p.id, p.name, p.description, p.path, p.color, p.created_at, p.updated_at
                     FROM thread_projects tp
                     INNER JOIN projects p ON p.id = tp.project_id
                     ORDER BY tp.added_at ASC, p.name ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        Project {
                            id: r.get(1)?,
                            name: r.get(2)?,
                            description: r.get(3)?,
                            path: r.get(4)?,
                            color: r.get(5)?,
                            created_at: r.get(6)?,
                            updated_at: r.get(7)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (tid, proj) = r.map_err(|e| e.to_string())?;
                if wanted.contains(tid.as_str()) {
                    proj_map.entry(tid).or_default().push(proj);
                }
            }
        }

        for t in threads.iter_mut() {
            if let Some(parts) = p_map.remove(&t.id) {
                t.participants = parts;
            }
            if let Some(projs) = proj_map.remove(&t.id) {
                t.projects = projs;
            }
        }
        Ok(())
    }

    pub fn list_threads(&self) -> Result<Vec<Thread>, String> {
        self.list_threads_filtered(false)
    }

    pub fn list_threads_filtered(&self, include_side_threads: bool) -> Result<Vec<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = if include_side_threads {
            format!("{THREAD_SELECT_PREFIX} ORDER BY t.pinned DESC, t.last_message_at DESC")
        } else {
            format!(
                "{THREAD_SELECT_PREFIX} WHERE t.parent_thread_id IS NULL ORDER BY t.pinned DESC, t.last_message_at DESC"
            )
        };
        let mut stmt = conn.prepare_cached(&sql).map_err(|e| e.to_string())?;
        let mut out: Vec<Thread> = stmt
            .query_map([], Self::row_to_thread)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Self::hydrate_threads_conn(&conn, &mut out)?;
        Ok(out)
    }

    pub fn get_thread(&self, id: &str) -> Result<Option<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = format!("{THREAD_SELECT_PREFIX} WHERE t.id = ?1");
        let mut stmt = conn.prepare_cached(&sql).map_err(|e| e.to_string())?;
        let found: Option<Thread> = stmt
            .query_row(params![id], Self::row_to_thread)
            .optional()
            .map_err(|e| e.to_string())?;
        match found {
            Some(mut t) => {
                t.participants = Self::list_thread_participants_conn(&conn, &t.id)?;
                t.projects = Self::list_thread_projects_conn(&conn, &t.id)?;
                Ok(Some(t))
            }
            None => Ok(None),
        }
    }

    pub fn list_side_threads(&self, parent_thread_id: &str) -> Result<Vec<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = format!(
            "{THREAD_SELECT_PREFIX} WHERE t.parent_thread_id = ?1 AND t.decision_id IS NULL ORDER BY t.last_message_at DESC"
        );
        let mut stmt = conn.prepare_cached(&sql).map_err(|e| e.to_string())?;
        let mut out: Vec<Thread> = stmt
            .query_map(params![parent_thread_id], Self::row_to_thread)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Self::hydrate_threads_conn(&conn, &mut out)?;
        Ok(out)
    }

    pub fn find_side_thread_by_message(
        &self,
        parent_thread_id: &str,
        parent_message_id: &str,
    ) -> Result<Option<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = format!(
            "{THREAD_SELECT_PREFIX} WHERE t.parent_thread_id = ?1 AND t.parent_message_id = ?2 AND t.decision_id IS NULL ORDER BY t.created_at ASC LIMIT 1"
        );
        let mut stmt = conn.prepare_cached(&sql).map_err(|e| e.to_string())?;
        let found: Option<Thread> = stmt
            .query_row(params![parent_thread_id, parent_message_id], Self::row_to_thread)
            .optional()
            .map_err(|e| e.to_string())?;
        match found {
            Some(mut t) => {
                t.participants = Self::list_thread_participants_conn(&conn, &t.id)?;
                t.projects = Self::list_thread_projects_conn(&conn, &t.id)?;
                Ok(Some(t))
            }
            None => Ok(None),
        }
    }

    fn derive_side_thread_title(
        explicit_title: Option<&str>,
        anchored_message: Option<&ThreadMessage>,
    ) -> String {
        if let Some(t) = explicit_title.map(str::trim).filter(|s| !s.is_empty()) {
            return t.to_string();
        }
        if let Some(msg) = anchored_message {
            for line in msg.content.lines() {
                let cleaned: String = line
                    .chars()
                    .filter(|c| !matches!(c, '#' | '*' | '`' | '>' | '_' | '~' | '[' | ']'))
                    .collect();
                let normalized = cleaned
                    .trim_start_matches(|c: char| c == '-' || c == '•' || c.is_whitespace())
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if !normalized.is_empty() {
                    let truncated: String = normalized.chars().take(54).collect();
                    return truncated.trim().to_string();
                }
            }
        }
        "Side Thread".to_string()
    }

    pub fn create_or_get_side_thread(
        &self,
        parent_thread_id: &str,
        req: CreateSideThreadReq,
    ) -> Result<(Thread, bool), String> {
        let parent = self
            .get_thread(parent_thread_id)?
            .ok_or_else(|| "Parent thread not found".to_string())?;

        // Keep nesting 1-level deep by attaching to the root parent if parent is already a side thread
        let root_parent = if let Some(ref grand_parent_id) = parent.parent_thread_id {
            self.get_thread(grand_parent_id)?.unwrap_or(parent)
        } else {
            parent
        };

        let parent_message_id = req
            .parent_message_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let anchored_message = if let Some(ref msg_id) = parent_message_id {
            let msg = self
                .get_thread_message(msg_id)?
                .filter(|m| m.thread_id == root_parent.id)
                .ok_or_else(|| "Parent message not found in thread".to_string())?;
            if let Some(existing) = self.find_side_thread_by_message(&root_parent.id, msg_id)? {
                let _ = self.ensure_decisions_for_message(
                    &root_parent.id,
                    &msg.id,
                    &msg.content,
                    Some(&existing.id),
                );
                let refreshed = self.get_thread(&existing.id)?.unwrap_or(existing);
                return Ok((refreshed, false));
            }
            Some(msg)
        } else {
            None
        };

        let title =
            Self::derive_side_thread_title(req.title.as_deref(), anchored_message.as_ref());
        let topic = req
            .topic
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| root_parent.topic.clone());

        let participant_ids = if req.participant_ids.is_empty() {
            root_parent
                .participants
                .iter()
                .map(|p| p.bot_id.clone())
                .collect()
        } else {
            req.participant_ids
        };

        let created = self.create_thread(CreateThreadReq {
            title,
            slug: None,
            topic: Some(topic),
            participant_ids,
            team_ids: Vec::new(),
            project_ids: root_parent.projects.iter().map(|p| p.id.clone()).collect(),
            created_by_bot_id: None,
            origin_message_id: None,
            initial_message: req.initial_message,
            parent_thread_id: Some(root_parent.id.clone()),
            parent_message_id,
            execution_mode: None,
            acp_working_dir: None,
        })?;

        if let Some(ref msg) = anchored_message {
            let _ = self.ensure_decisions_for_message(
                &root_parent.id,
                &msg.id,
                &msg.content,
                Some(&created.id),
            );
            let refreshed = self.get_thread(&created.id)?.unwrap_or(created);
            return Ok((refreshed, true));
        }

        Ok((created, true))
    }

    pub fn create_thread(&self, req: CreateThreadReq) -> Result<Thread, String> {
        let topic = req.topic.unwrap_or_default().trim().to_string();
        let raw_title = req.title.trim();
        let title = if !raw_title.is_empty() {
            raw_title.to_string()
        } else {
            topic
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        if title.is_empty() {
            return Err("Thread title cannot be empty".to_string());
        }
        let slug = req
            .slug
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(orchestrator::slugify)
            .unwrap_or_else(|| orchestrator::slugify(&title));
        let execution_mode = "orchestrated".to_string();
        let acp_working_dir = req
            .acp_working_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let id = format!("thr-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();

        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO threads (id, title, slug, topic, status, created_by_bot_id, origin_message_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at, parent_thread_id, parent_message_id, execution_mode, acp_working_dir)
                 VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?6, 0, 0, '', ?7, ?7, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id,
                    title,
                    slug,
                    topic,
                    req.created_by_bot_id,
                    req.origin_message_id,
                    now,
                    req.parent_thread_id,
                    req.parent_message_id,
                    execution_mode,
                    acp_working_dir
                ],
            )
            .map_err(|e| e.to_string())?;

            // Add creator as lead if specified and exists
            if let Some(ref creator_id) = req.created_by_bot_id {
                let exists: i64 = tx
                    .query_row("SELECT COUNT(*) FROM bots WHERE id = ?1", params![creator_id], |r| r.get(0))
                    .unwrap_or(0);
                if exists > 0 {
                    tx.execute(
                        "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                         VALUES (?1, ?2, 1, ?3)",
                        params![id, creator_id, now],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }

            // Expand any requested team_ids into their member bot_ids and merge (deduped) with participant_ids
            let mut merged_ids: Vec<String> = Vec::new();
            for pid in &req.participant_ids {
                if !merged_ids.contains(pid) {
                    merged_ids.push(pid.clone());
                }
            }
            for team_id in &req.team_ids {
                let mut stmt = tx
                    .prepare(
                        "SELECT tm.bot_id
                         FROM team_members tm
                         INNER JOIN bots b ON b.id = tm.bot_id
                         WHERE tm.team_id = ?1
                         ORDER BY tm.added_at ASC, b.name ASC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![team_id], |r| r.get::<_, String>(0))
                    .map_err(|e| e.to_string())?;
                for row in rows {
                    let bid = row.map_err(|e| e.to_string())?;
                    if !merged_ids.contains(&bid) {
                        merged_ids.push(bid);
                    }
                }
            }

            // Resolve explicit bots (if any); empty participant_ids stays empty (`participants: []`)
            // so chats run cleanly with the neutral plain-LLM harness decoupled from job-runner bots.
            let mut resolved_participants: Vec<String> = Vec::new();
            for pid in &merged_ids {
                let exists: Option<String> = tx
                    .query_row("SELECT id FROM bots WHERE id = ?1", params![pid], |r| r.get(0))
                    .optional()
                    .map_err(|e| e.to_string())?;
                if exists.is_some() {
                    resolved_participants.push(pid.clone());
                } else {
                    return Err(format!("Participant bot '{}' not found", pid));
                }
            }

            // Add requested participants (first participant is lead when not created by a bot)
            for (idx, pid) in resolved_participants.iter().enumerate() {
                let is_lead = if req.created_by_bot_id.is_none() && idx == 0 {
                    1i64
                } else {
                    0i64
                };
                tx.execute(
                    "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![id, pid, is_lead, now],
                )
                .map_err(|e| e.to_string())?;
            }

            // Merge explicit project_ids + projects attached to any requested team_ids
            let mut merged_project_ids: Vec<String> = Vec::new();
            for pid in &req.project_ids {
                if !merged_project_ids.contains(pid) {
                    merged_project_ids.push(pid.clone());
                }
            }
            for team_id in &req.team_ids {
                let mut stmt = tx
                    .prepare(
                        "SELECT tp.project_id
                         FROM team_projects tp
                         INNER JOIN projects p ON p.id = tp.project_id
                         WHERE tp.team_id = ?1
                         ORDER BY tp.added_at ASC, p.name ASC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![team_id], |r| r.get::<_, String>(0))
                    .map_err(|e| e.to_string())?;
                for row in rows {
                    let pid = row.map_err(|e| e.to_string())?;
                    if !merged_project_ids.contains(&pid) {
                        merged_project_ids.push(pid);
                    }
                }
            }
            for (idx, pid) in merged_project_ids.iter().enumerate() {
                let exists: i64 = tx
                    .query_row("SELECT COUNT(*) FROM projects WHERE id = ?1", params![pid], |r| {
                        r.get(0)
                    })
                    .unwrap_or(0);
                if exists > 0 {
                    let added_at = (Utc::now() + Duration::milliseconds(idx as i64)).to_rfc3339();
                    tx.execute(
                        "INSERT OR IGNORE INTO thread_projects (thread_id, project_id, added_at)
                         VALUES (?1, ?2, ?3)",
                        params![id, pid, added_at],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }

            if let Some(ref initial) = req.initial_message {
                let trimmed_init = initial.trim();
                if !trimmed_init.is_empty() {
                    let msg_id = format!("tmsg-{}", Uuid::new_v4());
                    let request_id = format!("req_{}", &Uuid::new_v4().to_string()[..12]);
                    let preview: String = trimmed_init
                        .lines()
                        .next()
                        .unwrap_or("")
                        .replace("**", "")
                        .replace('`', "")
                        .trim()
                        .to_string();
                    tx.execute(
                        "INSERT INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider, content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at)
                         VALUES (?1, ?2, 'system', NULL, 'System', NULL, NULL, NULL, ?3, NULL, '[]', '[]', '[]', NULL, ?4, ?5)",
                        params![msg_id, id, trimmed_init, request_id, now],
                    )
                    .map_err(|e| e.to_string())?;
                    tx.execute(
                        "UPDATE threads SET last_message_preview=?1, last_message_at=?2, updated_at=?2 WHERE id=?3",
                        params![preview, now, id],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }

            tx.commit().map_err(|e| e.to_string())?;
        }

        self.get_thread(&id)?
            .ok_or_else(|| "Thread not found after creation".to_string())
    }

    pub fn update_thread(&self, id: &str, req: UpdateThreadReq) -> Result<Option<Thread>, String> {
        let existing = match self.get_thread(id)? {
            Some(t) => t,
            None => return Ok(None),
        };
        let now = Utc::now().to_rfc3339();
        let title_provided = req.title.is_some();
        let title = match req.title {
            Some(t) => {
                let trimmed = t.trim().to_string();
                if trimmed.is_empty() {
                    return Err("Thread title cannot be empty".to_string());
                }
                trimmed
            }
            None => existing.title.clone(),
        };
        let slug = match req.slug {
            Some(s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    orchestrator::derive_thread_slug(&title)
                } else {
                    orchestrator::derive_thread_slug(trimmed)
                }
            }
            None => {
                if title_provided && title != existing.title {
                    orchestrator::derive_thread_slug(&title)
                } else {
                    existing.slug.clone()
                }
            }
        };
        let topic = req.topic.unwrap_or(existing.topic);
        let status = req.status.unwrap_or(existing.status);
        let pinned = req.pinned.unwrap_or(existing.pinned);
        let unread_count = req.unread_count.unwrap_or(existing.unread_count);

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET title=?1, slug=?2, topic=?3, status=?4, pinned=?5, unread_count=?6, updated_at=?7 WHERE id=?8",
                params![title, slug, topic, status, pinned as i64, unread_count, now, id],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_thread(id)
    }

    pub fn update_thread_workflow(
        &self,
        thread_id: &str,
        workflow: Option<&ThreadWorkflow>,
    ) -> Result<Option<Thread>, String> {
        if self.get_thread(thread_id)?.is_none() {
            return Ok(None);
        }
        let now = Utc::now().to_rfc3339();
        let workflow_json = match workflow {
            Some(wf) => Some(serde_json::to_string(wf).map_err(|e| e.to_string())?),
            None => None,
        };
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET workflow_json = ?1, updated_at = ?2 WHERE id = ?3",
                params![workflow_json, now, thread_id],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_thread(thread_id)
    }

    pub fn set_thread_worktree(
        &self,
        thread_id: &str,
        wt_path: Option<&str>,
        branch: Option<&str>,
        base_repo: Option<&str>,
    ) -> Result<Option<Thread>, String> {
        if self.get_thread(thread_id)?.is_none() {
            return Ok(None);
        }
        let now = Utc::now().to_rfc3339();
        let normalize = |val: Option<&str>| -> Option<String> {
            val.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let wt_path_val = normalize(wt_path);
        let branch_val = normalize(branch);
        let base_repo_val = normalize(base_repo);
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads
                 SET acp_working_dir = ?1, worktree_branch = ?2, worktree_base_repo = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![wt_path_val, branch_val, base_repo_val, now, thread_id],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_thread(thread_id)
    }

    /// Auto-updates a main thread's title, slug (and empty topic) when its workflow
    /// Goal is defined or refined, while safeguarding explicit manual renames.
    /// Records `wf.auto_thread_title` whenever auto-naming applies.
    pub fn sync_thread_title_from_goal(
        &self,
        thread: &Thread,
        wf: &mut ThreadWorkflow,
        prev_goal: Option<&str>,
        prev_auto_title: Option<&str>,
        explicit_title: Option<&str>,
    ) -> Result<Option<Thread>, String> {
        let Some((new_title, new_slug)) = orchestrator::plan_thread_title_update_for_goal(
            thread,
            prev_goal,
            prev_auto_title,
            explicit_title,
            &wf.goal,
        ) else {
            return Ok(None);
        };
        wf.auto_thread_title = Some(new_title.clone());
        let topic = if thread.topic.trim().is_empty() && !wf.goal.trim().is_empty() {
            Some(wf.goal.trim().to_string())
        } else {
            None
        };
        if new_title == thread.title && new_slug == thread.slug && topic.is_none() {
            return Ok(None);
        }
        self.update_thread(
            &thread.id,
            UpdateThreadReq {
                title: Some(new_title),
                slug: Some(new_slug),
                topic,
                ..Default::default()
            },
        )
    }

    pub fn delete_thread(&self, id: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM artifacts WHERE scope_type = 'thread' AND scope_id = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM threads WHERE parent_thread_id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        let n = tx
            .execute("DELETE FROM threads WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn add_thread_participant(
        &self,
        thread_id: &str,
        bot_id: &str,
        is_lead: bool,
    ) -> Result<Option<(ThreadParticipant, Thread)>, String> {
        if self.get_thread(thread_id)?.is_none() {
            return Ok(None);
        }
        if self.get_bot(bot_id)?.is_none() {
            return Err("Bot not found".to_string());
        }
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![thread_id, bot_id, is_lead as i64, now],
            )
            .map_err(|e| e.to_string())?;
            if is_lead {
                conn.execute(
                    "UPDATE thread_participants SET is_lead = 1 WHERE thread_id = ?1 AND bot_id = ?2",
                    params![thread_id, bot_id],
                )
                .map_err(|e| e.to_string())?;
            }
            conn.execute(
                "UPDATE threads SET updated_at = ?1 WHERE id = ?2",
                params![now, thread_id],
            )
            .map_err(|e| e.to_string())?;
        }
        let thread = self
            .get_thread(thread_id)?
            .ok_or_else(|| "Thread not found".to_string())?;
        let participant = thread
            .participants
            .iter()
            .find(|p| p.bot_id == bot_id)
            .cloned()
            .ok_or_else(|| "Participant not found".to_string())?;
        Ok(Some((participant, thread)))
    }

    pub fn remove_thread_participant(
        &self,
        thread_id: &str,
        bot_id: &str,
    ) -> Result<Option<Thread>, String> {
        if self.get_thread(thread_id)?.is_none() {
            return Ok(None);
        }
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "DELETE FROM thread_participants WHERE thread_id = ?1 AND bot_id = ?2",
                params![thread_id, bot_id],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET updated_at = ?1 WHERE id = ?2",
                params![now, thread_id],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_thread(thread_id)
    }

    fn row_to_thread_message(r: &rusqlite::Row<'_>) -> rusqlite::Result<ThreadMessage> {
        let mentions_str: String = r.get(10)?;
        let att_str: String = r.get(11)?;
        let react_str: String = r.get(12)?;
        let meta_str: Option<String> = r.get(13)?;
        Ok(ThreadMessage {
            id: r.get(0)?,
            thread_id: r.get(1)?,
            sender_type: r.get(2)?,
            sender_bot_id: r.get(3)?,
            sender_name: r.get(4)?,
            sender_shape: r.get(5)?,
            sender_color: r.get(6)?,
            sender_provider: r.get(7)?,
            content: r.get(8)?,
            reply_to_id: r.get(9)?,
            mentions: parse_json_vec(&mentions_str),
            attachments: parse_json_vec(&att_str),
            reactions: parse_json_vec(&react_str),
            metadata: meta_str.and_then(|s| serde_json::from_str(&s).ok()),
            request_id: r.get(14)?,
            created_at: r.get(15)?,
            side_thread_id: None,
            side_thread_reply_count: 0,
            decision_count: 0,
            open_decision_count: 0,
            artifacts: Vec::new(),
        })
    }

    pub fn list_thread_messages(&self, thread_id: &str) -> Result<Vec<ThreadMessage>, String> {
        self.list_thread_messages_paginated(thread_id, None, None)
    }

    pub fn list_thread_messages_paginated(
        &self,
        thread_id: &str,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<Vec<ThreadMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let lim = limit.map(|l| l as i64).unwrap_or(-1);
        let off = offset.unwrap_or(0) as i64;
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider,
                        content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at
                 FROM thread_messages
                 WHERE thread_id = ?1
                 ORDER BY created_at ASC, rowid ASC
                 LIMIT ?2 OFFSET ?3",
            )
            .map_err(|e| e.to_string())?;
        let mut out: Vec<ThreadMessage> = stmt
            .query_map(params![thread_id, lim, off], Self::row_to_thread_message)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        if !out.is_empty() {
            let mut side_stmt = conn
                .prepare_cached(
                    "SELECT t.parent_message_id, t.id,
                            (SELECT COUNT(*) FROM thread_messages m WHERE m.thread_id = t.id AND m.sender_type != 'system') AS reply_count
                     FROM threads t
                     WHERE t.parent_thread_id = ?1 AND t.parent_message_id IS NOT NULL AND t.decision_id IS NULL
                     ORDER BY t.created_at ASC",
                )
                .map_err(|e| e.to_string())?;
            let mut side_map: std::collections::HashMap<String, (String, i64)> =
                std::collections::HashMap::new();
            let side_rows = side_stmt
                .query_map(params![thread_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in side_rows {
                let (parent_msg_id, side_id, reply_count) = r.map_err(|e| e.to_string())?;
                side_map.entry(parent_msg_id).or_insert((side_id, reply_count));
            }
            for msg in &mut out {
                if let Some((side_id, reply_count)) = side_map.get(&msg.id) {
                    msg.side_thread_id = Some(side_id.clone());
                    msg.side_thread_reply_count = *reply_count;
                }
            }

            // Hydrate decision_count and open_decision_count in O(M + D)
            let mut dec_stmt = conn
                .prepare_cached(
                    "SELECT id, source_message_id, side_thread_id, status
                     FROM thread_decisions
                     WHERE thread_id = ?1 OR side_thread_id = ?1",
                )
                .map_err(|e| e.to_string())?;
            let mut by_source: std::collections::HashMap<String, Vec<(usize, bool)>> =
                std::collections::HashMap::new();
            let mut by_side: std::collections::HashMap<String, Vec<(usize, bool)>> =
                std::collections::HashMap::new();
            let mut dec_idx = 0usize;
            let dec_rows = dec_stmt
                .query_map(params![thread_id], |r| {
                    Ok((
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in dec_rows {
                let (src_mid, side_tid, status) = r.map_err(|e| e.to_string())?;
                let is_open = status == "open";
                if let Some(m) = src_mid {
                    by_source.entry(m).or_default().push((dec_idx, is_open));
                }
                if let Some(s) = side_tid {
                    by_side.entry(s).or_default().push((dec_idx, is_open));
                }
                dec_idx += 1;
            }

            if dec_idx > 0 {
                let mut seen: Vec<usize> = Vec::new();
                for msg in &mut out {
                    let src_list = by_source.get(&msg.id);
                    let side_list = msg.side_thread_id.as_deref().and_then(|s| by_side.get(s));
                    match (src_list, side_list) {
                        (None, None) => {}
                        (Some(list), None) | (None, Some(list)) => {
                            msg.decision_count = list.len() as i64;
                            msg.open_decision_count = list.iter().filter(|(_, o)| *o).count() as i64;
                        }
                        (Some(s1), Some(s2)) => {
                            seen.clear();
                            let mut total = 0i64;
                            let mut open = 0i64;
                            for &(idx, is_open) in s1.iter().chain(s2.iter()) {
                                if !seen.contains(&idx) {
                                    seen.push(idx);
                                    total += 1;
                                    if is_open {
                                        open += 1;
                                    }
                                }
                            }
                            msg.decision_count = total;
                            msg.open_decision_count = open;
                        }
                    }
                }
            }

            let ids: Vec<String> = out.iter().map(|m| m.id.clone()).collect();
            let mut art_map = Self::load_artifacts_by_message_ids_conn(&conn, &ids)?;
            for msg in &mut out {
                if let Some(arts) = art_map.remove(&msg.id) {
                    msg.artifacts = arts;
                }
            }
        }

        Ok(out)
    }

    pub fn get_thread_message(&self, id: &str) -> Result<Option<ThreadMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut msg = conn
            .query_row(
                "SELECT id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider,
                        content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at
                 FROM thread_messages WHERE id = ?1",
                params![id],
                Self::row_to_thread_message,
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(ref mut m) = msg {
            let art_map = Self::load_artifacts_by_message_ids_conn(&conn, &[m.id.clone()])?;
            if let Some(arts) = art_map.get(&m.id) {
                m.artifacts = arts.clone();
            }
        }
        Ok(msg)
    }

    pub fn update_thread_message(&self, id: &str, content: &str) -> Result<Option<ThreadMessage>, String> {
        let now = Utc::now().to_rfc3339();
        let preview: String = content
            .lines()
            .next()
            .unwrap_or("")
            .replace("**", "")
            .replace('`', "")
            .trim()
            .to_string();
        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            let thread_id: Option<String> = tx
                .query_row("SELECT thread_id FROM thread_messages WHERE id = ?1", params![id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            let Some(thread_id) = thread_id else {
                return Ok(None);
            };
            tx.execute(
                "UPDATE thread_messages SET content = ?1 WHERE id = ?2",
                params![content, id],
            )
            .map_err(|e| e.to_string())?;
            let latest_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM thread_messages WHERE thread_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    params![thread_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if latest_id.as_deref() == Some(id) {
                tx.execute(
                    "UPDATE threads SET last_message_preview = ?1, updated_at = ?2 WHERE id = ?3",
                    params![preview, now, thread_id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        self.get_thread_message(id)
    }

    pub fn replace_thread_message_content(
        &self,
        id: &str,
        content: &str,
        mentions: Vec<String>,
    ) -> Result<Option<ThreadMessage>, String> {
        let now = Utc::now().to_rfc3339();
        let mentions_json = serde_json::to_string(&mentions).map_err(|e| e.to_string())?;
        let preview: String = content
            .lines()
            .next()
            .unwrap_or("")
            .replace("**", "")
            .replace('`', "")
            .trim()
            .to_string();
        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            let thread_id: Option<String> = tx
                .query_row("SELECT thread_id FROM thread_messages WHERE id = ?1", params![id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            let Some(thread_id) = thread_id else {
                return Ok(None);
            };
            tx.execute(
                "UPDATE thread_messages SET content = ?1, mentions_json = ?2 WHERE id = ?3",
                params![content, mentions_json, id],
            )
            .map_err(|e| e.to_string())?;
            let latest_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM thread_messages WHERE thread_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    params![thread_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if latest_id.as_deref() == Some(id) {
                tx.execute(
                    "UPDATE threads SET last_message_preview = ?1, updated_at = ?2 WHERE id = ?3",
                    params![preview, now, thread_id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        self.get_thread_message(id)
    }

    pub fn delete_thread_message(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM thread_messages WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_thread_message(
        &self,
        thread_id: &str,
        sender_type: &str,
        sender_bot_id: Option<String>,
        sender_name: &str,
        sender_shape: Option<String>,
        sender_color: Option<String>,
        sender_provider: Option<String>,
        content: &str,
        reply_to_id: Option<String>,
        mentions: Vec<String>,
        attachments: Vec<Attachment>,
        metadata: Option<serde_json::Value>,
        increment_unread: bool,
    ) -> Result<ThreadMessage, String> {
        let id = format!("tmsg-{}", Uuid::new_v4());
        let request_id = format!("req_{}", &Uuid::new_v4().to_string()[..12]);
        let now = Utc::now().to_rfc3339();
        let mentions_json = serde_json::to_string(&mentions).map_err(|e| e.to_string())?;
        let att_json = serde_json::to_string(&attachments).map_err(|e| e.to_string())?;
        let meta_json = metadata
            .as_ref()
            .map(|m| serde_json::to_string(m).unwrap_or_default());

        let preview = if !content.trim().is_empty() {
            content
                .lines()
                .next()
                .unwrap_or("")
                .replace("**", "")
                .replace('`', "")
                .trim()
                .to_string()
        } else if !attachments.is_empty() {
            format!("Sent {}", attachments[0].original_name)
        } else {
            String::new()
        };

        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider, content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, '[]', ?13, ?14, ?15)",
                params![
                    id,
                    thread_id,
                    sender_type,
                    sender_bot_id,
                    sender_name,
                    sender_shape,
                    sender_color,
                    sender_provider,
                    content,
                    reply_to_id,
                    mentions_json,
                    att_json,
                    meta_json,
                    request_id,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;

            if increment_unread {
                tx.execute(
                    "UPDATE threads SET last_message_preview=?1, last_message_at=?2, updated_at=?2, unread_count = unread_count + 1 WHERE id=?3",
                    params![preview, now, thread_id],
                )
                .map_err(|e| e.to_string())?;
            } else {
                tx.execute(
                    "UPDATE threads SET last_message_preview=?1, last_message_at=?2, updated_at=?2 WHERE id=?3",
                    params![preview, now, thread_id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }

        Ok(ThreadMessage {
            id,
            thread_id: thread_id.to_string(),
            sender_type: sender_type.to_string(),
            sender_bot_id,
            sender_name: sender_name.to_string(),
            sender_shape,
            sender_color,
            sender_provider,
            content: content.to_string(),
            reply_to_id,
            mentions,
            attachments,
            reactions: Vec::new(),
            metadata,
            request_id,
            created_at: now,
            side_thread_id: None,
            side_thread_reply_count: 0,
            decision_count: 0,
            open_decision_count: 0,
            artifacts: Vec::new(),
        })
    }

    pub fn update_thread_message_metadata(
        &self,
        id: &str,
        metadata: serde_json::Value,
    ) -> Result<Option<ThreadMessage>, String> {
        let meta_json = serde_json::to_string(&metadata).map_err(|e| e.to_string())?;
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let changed = conn
                .execute(
                    "UPDATE thread_messages SET metadata_json = ?1 WHERE id = ?2",
                    params![meta_json, id],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Ok(None);
            }
        }
        self.get_thread_message(id)
    }

    pub fn toggle_thread_reaction(
        &self,
        message_id: &str,
        emoji: &str,
    ) -> Result<Option<ThreadMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT thread_id, reactions_json FROM thread_messages WHERE id = ?1",
                params![message_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let Some((thread_id, react_str)) = row else {
            return Ok(None);
        };
        let mut reactions: Vec<Reaction> = serde_json::from_str(&react_str).unwrap_or_default();
        if let Some(pos) = reactions.iter().position(|r| r.emoji == emoji) {
            reactions.remove(pos);
        } else {
            reactions.push(Reaction {
                emoji: emoji.to_string(),
                count: 1,
            });
        }
        let new_json = serde_json::to_string(&reactions).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE thread_messages SET reactions_json = ?1 WHERE id = ?2",
            params![new_json, message_id],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);

        let msgs = self.list_thread_messages(&thread_id)?;
        Ok(msgs.into_iter().find(|m| m.id == message_id))
    }

    // ========================================================================
    // Thread Decisions CRUD & Sub-Chats
    // ========================================================================

    fn row_to_decision(r: &rusqlite::Row<'_>) -> rusqlite::Result<ThreadDecision> {
        let raw_cat: String = r.get(13)?;
        let category = if raw_cat.trim().eq_ignore_ascii_case("technical") {
            "technical".to_string()
        } else {
            "product".to_string()
        };
        Ok(ThreadDecision {
            id: r.get(0)?,
            thread_id: r.get(1)?,
            side_thread_id: r.get(2)?,
            source_message_id: r.get(3)?,
            title: r.get(4)?,
            summary: r.get(5)?,
            status: r.get(6)?,
            resolution: r.get(7)?,
            sub_thread_id: r.get(8)?,
            message_count: r.get(9)?,
            created_at: r.get(10)?,
            updated_at: r.get(11)?,
            resolved_at: r.get(12)?,
            category,
            refines_layer: r.get(14)?,
            refines_section: r.get(15)?,
            proposed_change: r.get(16)?,
        })
    }

    pub fn list_thread_decisions(
        &self,
        thread_id: &str,
        side_thread_id: Option<&str>,
    ) -> Result<Vec<ThreadDecision>, String> {
        let explicit_side = side_thread_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Determine if filtering by side_thread_id or main thread_id
        let filter_by_side: Option<String> = if let Some(sid) = explicit_side {
            Some(sid)
        } else {
            let parent_info: Option<(Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT parent_thread_id, decision_id FROM threads WHERE id = ?1",
                    params![thread_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            match parent_info {
                Some((Some(_), None)) => Some(thread_id.to_string()),
                _ => None,
            }
        };

        let (sql, param_val) = if let Some(sid) = filter_by_side {
            (
                "SELECT d.id, d.thread_id, d.side_thread_id, d.source_message_id, d.title, d.summary,
                        d.status, d.resolution, d.sub_thread_id,
                        CASE WHEN d.sub_thread_id IS NOT NULL
                             THEN (SELECT COUNT(*) FROM thread_messages m WHERE m.thread_id = d.sub_thread_id AND m.sender_type != 'system')
                             ELSE 0
                        END AS message_count,
                        d.created_at, d.updated_at, d.resolved_at,
                        d.category, d.refines_layer, d.refines_section, d.proposed_change
                 FROM thread_decisions d
                 WHERE d.side_thread_id = ?1
                 ORDER BY CASE WHEN d.status = 'open' THEN 0 ELSE 1 END, COALESCE(d.resolved_at, d.created_at) DESC, d.created_at DESC",
                sid,
            )
        } else {
            (
                "SELECT d.id, d.thread_id, d.side_thread_id, d.source_message_id, d.title, d.summary,
                        d.status, d.resolution, d.sub_thread_id,
                        CASE WHEN d.sub_thread_id IS NOT NULL
                             THEN (SELECT COUNT(*) FROM thread_messages m WHERE m.thread_id = d.sub_thread_id AND m.sender_type != 'system')
                             ELSE 0
                        END AS message_count,
                        d.created_at, d.updated_at, d.resolved_at,
                        d.category, d.refines_layer, d.refines_section, d.proposed_change
                 FROM thread_decisions d
                 WHERE d.thread_id = ?1
                 ORDER BY CASE WHEN d.status = 'open' THEN 0 ELSE 1 END, COALESCE(d.resolved_at, d.created_at) DESC, d.created_at DESC",
                thread_id.to_string(),
            )
        };

        let mut stmt = conn.prepare_cached(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![param_val], Self::row_to_decision)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_decision(&self, id: &str) -> Result<Option<ThreadDecision>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT d.id, d.thread_id, d.side_thread_id, d.source_message_id, d.title, d.summary,
                    d.status, d.resolution, d.sub_thread_id,
                    CASE WHEN d.sub_thread_id IS NOT NULL
                         THEN (SELECT COUNT(*) FROM thread_messages m WHERE m.thread_id = d.sub_thread_id AND m.sender_type != 'system')
                         ELSE 0
                    END AS message_count,
                    d.created_at, d.updated_at, d.resolved_at,
                    d.category, d.refines_layer, d.refines_section, d.proposed_change
             FROM thread_decisions d
             WHERE d.id = ?1",
            params![id],
            Self::row_to_decision,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_decision(
        &self,
        thread_id: &str,
        req: CreateDecisionReq,
    ) -> Result<ThreadDecision, String> {
        let title = req.title.trim().to_string();
        if title.is_empty() {
            return Err("Decision title cannot be empty".to_string());
        }
        let summary = req.summary.trim().to_string();

        let thread = self
            .get_thread(thread_id)?
            .ok_or_else(|| "Thread not found".to_string())?;

        // Resolve root main thread_id if called on a side thread
        let (root_thread_id, side_thread_id) = if let Some(ref parent_id) = thread.parent_thread_id
        {
            let side_id = req
                .side_thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    if thread.decision_id.is_none() {
                        Some(thread.id.clone())
                    } else {
                        None
                    }
                });
            (parent_id.clone(), side_id)
        } else {
            let side_id = req
                .side_thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            (thread.id.clone(), side_id)
        };

        let source_message_id = req
            .source_message_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let category =
            orchestrator::classify_decision_category(&title, &summary, req.category.as_deref());
        let refines_layer = orchestrator::normalize_refines_layer(req.refines_layer.as_deref());
        let refines_section = req
            .refines_section
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let proposed_change = req
            .proposed_change
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let id = format!("dec-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO thread_decisions (id, thread_id, side_thread_id, source_message_id, title, summary, status, resolution, sub_thread_id, category, refines_layer, refines_section, proposed_change, created_at, updated_at, resolved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', '', NULL, ?7, ?8, ?9, ?10, ?11, ?11, NULL)",
                params![
                    id,
                    root_thread_id,
                    side_thread_id,
                    source_message_id,
                    title,
                    summary,
                    category,
                    refines_layer,
                    refines_section,
                    proposed_change,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET updated_at = ?1 WHERE id = ?2",
                params![now, root_thread_id],
            )
            .map_err(|e| e.to_string())?;
        }

        self.get_decision(&id)?
            .ok_or_else(|| "Decision not found after creation".to_string())
    }

    fn ensure_decisions_inner(
        &self,
        thread_id: &str,
        source_message_id: Option<&str>,
        extracted: &[orchestrator::ExtractedDecision],
        side_thread_id: Option<&str>,
        dedupe_by_source_msg: bool,
    ) -> Result<(Vec<ThreadDecision>, Vec<ThreadDecision>), String> {
        if extracted.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }

        let thread = self
            .get_thread(thread_id)?
            .ok_or_else(|| "Thread not found".to_string())?;

        // Do not auto-extract nested decisions inside a decision sub-chat
        if thread.decision_id.is_some() {
            return Ok((Vec::new(), Vec::new()));
        }

        let (root_thread_id, effective_side_id) =
            if let Some(ref parent_id) = thread.parent_thread_id {
                let side_id = side_thread_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| Some(thread.id.clone()));
                (parent_id.clone(), side_id)
            } else {
                let side_id = side_thread_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                (thread.id.clone(), side_id)
            };

        let mut ensured_ids: Vec<String> = Vec::new();
        let mut created_set: std::collections::HashSet<String> = std::collections::HashSet::new();
        let now = Utc::now().to_rfc3339();

        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        {
            let tx = conn.transaction().map_err(|e| e.to_string())?;

            for item in extracted {
                let norm_title = item.title.trim().to_lowercase();
                if norm_title.is_empty() {
                    continue;
                }
                let existing: Option<(String, Option<String>)> = if dedupe_by_source_msg {
                    tx.query_row(
                        "SELECT id, side_thread_id FROM thread_decisions
                         WHERE thread_id = ?1 AND source_message_id = ?2 AND LOWER(TRIM(title)) = ?3
                         LIMIT 1",
                        params![root_thread_id, source_message_id, norm_title],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                } else {
                    tx.query_row(
                        "SELECT id, side_thread_id FROM thread_decisions
                         WHERE thread_id = ?1 AND LOWER(TRIM(title)) = ?2
                         LIMIT 1",
                        params![root_thread_id, norm_title],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                }
                .optional()
                .map_err(|e| e.to_string())?;

                if let Some((existing_id, existing_side)) = existing {
                    if existing_side.is_none() && effective_side_id.is_some() {
                        tx.execute(
                            "UPDATE thread_decisions SET side_thread_id = ?1, updated_at = ?2 WHERE id = ?3",
                            params![effective_side_id, now, existing_id],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    ensured_ids.push(existing_id);
                } else {
                    let dec_id = format!("dec-{}", Uuid::new_v4());
                    let category = orchestrator::classify_decision_category(
                        &item.title,
                        &item.summary,
                        item.category.as_deref(),
                    );
                    let refines_layer =
                        orchestrator::normalize_refines_layer(item.refines_layer.as_deref());
                    let refines_section = item
                        .refines_section
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let proposed_change = item
                        .proposed_change
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    tx.execute(
                        "INSERT INTO thread_decisions (id, thread_id, side_thread_id, source_message_id, title, summary, status, resolution, sub_thread_id, category, refines_layer, refines_section, proposed_change, created_at, updated_at, resolved_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', '', NULL, ?7, ?8, ?9, ?10, ?11, ?11, NULL)",
                        params![
                            dec_id,
                            root_thread_id,
                            effective_side_id,
                            source_message_id,
                            item.title,
                            item.summary,
                            category,
                            refines_layer,
                            refines_section,
                            proposed_change,
                            now
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                    ensured_ids.push(dec_id.clone());
                    created_set.insert(dec_id);
                }
            }

            if !ensured_ids.is_empty() {
                tx.execute(
                    "UPDATE threads SET updated_at = ?1 WHERE id = ?2",
                    params![now, root_thread_id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }

        if ensured_ids.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }

        // Single query to hydrate all ensured decisions without re-locking per ID
        let mut by_id: std::collections::HashMap<String, ThreadDecision> =
            std::collections::HashMap::with_capacity(ensured_ids.len());
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT d.id, d.thread_id, d.side_thread_id, d.source_message_id, d.title, d.summary,
                            d.status, d.resolution, d.sub_thread_id,
                            CASE WHEN d.sub_thread_id IS NOT NULL
                                 THEN (SELECT COUNT(*) FROM thread_messages m WHERE m.thread_id = d.sub_thread_id AND m.sender_type != 'system')
                                 ELSE 0
                            END AS message_count,
                            d.created_at, d.updated_at, d.resolved_at,
                            d.category, d.refines_layer, d.refines_section, d.proposed_change
                     FROM thread_decisions d
                     WHERE d.thread_id = ?1",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![root_thread_id], Self::row_to_decision)
                .map_err(|e| e.to_string())?;
            for r in rows {
                let d = r.map_err(|e| e.to_string())?;
                by_id.insert(d.id.clone(), d);
            }
        }

        let mut all_out = Vec::with_capacity(ensured_ids.len());
        let mut created_out = Vec::with_capacity(created_set.len());
        for id in &ensured_ids {
            if let Some(d) = by_id.get(id) {
                if created_set.contains(id) {
                    created_out.push(d.clone());
                }
                all_out.push(d.clone());
            }
        }
        Ok((all_out, created_out))
    }

    pub fn ensure_decisions_for_message(
        &self,
        thread_id: &str,
        source_message_id: &str,
        content: &str,
        side_thread_id: Option<&str>,
    ) -> Result<Vec<ThreadDecision>, String> {
        let extracted = orchestrator::extract_decisions_from_markdown(content);
        let (all, _) = self.ensure_decisions_inner(
            thread_id,
            Some(source_message_id),
            &extracted,
            side_thread_id,
            true,
        )?;
        Ok(all)
    }

    /// Deduplicates extracted decisions case-insensitively across the entire root thread
    /// (`(thread_id, LOWER(TRIM(title)))`) and returns `(all_matched, newly_created)`.
    pub fn ensure_decisions_from_extracted(
        &self,
        thread_id: &str,
        source_message_id: Option<&str>,
        extracted: &[orchestrator::ExtractedDecision],
        side_thread_id: Option<&str>,
    ) -> Result<(Vec<ThreadDecision>, Vec<ThreadDecision>), String> {
        self.ensure_decisions_inner(thread_id, source_message_id, extracted, side_thread_id, false)
    }

    pub fn open_decision_sub_chat(
        &self,
        decision_id: &str,
    ) -> Result<Option<(ThreadDecision, Thread, Vec<ThreadMessage>)>, String> {
        let Some(decision) = self.get_decision(decision_id)? else {
            return Ok(None);
        };

        // Idempotent: return existing sub-thread if already created
        if let Some(ref sub_id) = decision.sub_thread_id {
            if let Some(existing_sub) = self.get_thread(sub_id)? {
                let msgs = self.list_thread_messages(&existing_sub.id)?;
                return Ok(Some((decision, existing_sub, msgs)));
            }
        }

        // Inherit participants from side thread if present, else main thread
        let source_thread = decision
            .side_thread_id
            .as_deref()
            .and_then(|sid| self.get_thread(sid).ok().flatten())
            .filter(|t| !t.participants.is_empty())
            .or_else(|| self.get_thread(&decision.thread_id).ok().flatten());

        let participant_ids: Vec<String> = source_thread
            .as_ref()
            .map(|t| t.participants.iter().map(|p| p.bot_id.clone()).collect())
            .unwrap_or_default();
        let parent_project_ids: Vec<String> = source_thread
            .as_ref()
            .map(|t| t.projects.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();

        let topic = if !decision.summary.trim().is_empty() {
            decision.summary.trim().to_string()
        } else {
            format!("Decision: {}", decision.title)
        };

        let sub_thread = self.create_thread(CreateThreadReq {
            title: decision.title.clone(),
            slug: None,
            topic: Some(topic),
            participant_ids,
            team_ids: Vec::new(),
            project_ids: parent_project_ids,
            created_by_bot_id: None,
            origin_message_id: None,
            initial_message: None,
            parent_thread_id: Some(decision.thread_id.clone()),
            parent_message_id: decision.source_message_id.clone(),
            execution_mode: None,
            acp_working_dir: None,
        })?;

        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET decision_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![decision.id, now, sub_thread.id],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE thread_decisions SET sub_thread_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![sub_thread.id, now, decision.id],
            )
            .map_err(|e| e.to_string())?;
        }

        let updated_decision = self
            .get_decision(&decision.id)?
            .unwrap_or(decision);
        let updated_sub = self
            .get_thread(&sub_thread.id)?
            .unwrap_or(sub_thread);
        let msgs = self.list_thread_messages(&updated_sub.id)?;
        Ok(Some((updated_decision, updated_sub, msgs)))
    }

    pub fn update_decision(
        &self,
        id: &str,
        req: UpdateDecisionReq,
    ) -> Result<Option<ThreadDecision>, String> {
        let Some(existing) = self.get_decision(id)? else {
            return Ok(None);
        };

        let title = match req.title {
            Some(t) => {
                let trimmed = t.trim().to_string();
                if trimmed.is_empty() {
                    return Err("Decision title cannot be empty".to_string());
                }
                trimmed
            }
            None => existing.title,
        };
        let summary = req
            .summary
            .map(|s| s.trim().to_string())
            .unwrap_or(existing.summary);
        let resolution = req
            .resolution
            .map(|s| s.trim().to_string())
            .unwrap_or(existing.resolution);
        let category = match req.category.as_deref() {
            Some(raw) => orchestrator::normalize_decision_category(Some(raw)).unwrap_or(existing.category),
            None => existing.category,
        };
        let refines_layer = match req.refines_layer {
            Some(ref raw) => orchestrator::normalize_refines_layer(Some(raw)),
            None => existing.refines_layer,
        };
        let refines_section = match req.refines_section {
            Some(raw) => {
                let t = raw.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            }
            None => existing.refines_section,
        };
        let proposed_change = match req.proposed_change {
            Some(raw) => {
                let t = raw.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            }
            None => existing.proposed_change,
        };

        let now = Utc::now().to_rfc3339();
        let (status, resolved_at) = match req.status {
            Some(s) => {
                let norm = s.trim().to_lowercase();
                if norm != "open" && norm != "resolved" {
                    return Err("Decision status must be 'open' or 'resolved'".to_string());
                }
                let r_at = if norm == "resolved" {
                    existing.resolved_at.or_else(|| Some(now.clone()))
                } else {
                    None
                };
                (norm, r_at)
            }
            None => (existing.status, existing.resolved_at),
        };

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE thread_decisions
                 SET title = ?1, summary = ?2, status = ?3, resolution = ?4, category = ?5, refines_layer = ?6, refines_section = ?7, proposed_change = ?8, updated_at = ?9, resolved_at = ?10
                 WHERE id = ?11",
                params![
                    title,
                    summary,
                    status,
                    resolution,
                    category,
                    refines_layer,
                    refines_section,
                    proposed_change,
                    now,
                    resolved_at,
                    id
                ],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET updated_at = ?1 WHERE id = ?2",
                params![now, existing.thread_id],
            )
            .map_err(|e| e.to_string())?;
        }

        self.get_decision(id)
    }

    pub fn delete_decision(&self, id: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let sub_thread_id: Option<Option<String>> = tx
            .query_row(
                "SELECT sub_thread_id FROM thread_decisions WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let Some(sub_opt) = sub_thread_id else {
            return Ok(false);
        };

        let n = tx
            .execute("DELETE FROM thread_decisions WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;

        if let Some(sub_id) = sub_opt {
            tx.execute("DELETE FROM threads WHERE id = ?1", params![sub_id])
                .map_err(|e| e.to_string())?;
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn search(&self, query: &str) -> Result<SearchResults, String> {
        let q = query.trim().to_lowercase();
        let all_bots = self.list_bots()?;
        let all_threads = self.list_threads()?;
        if q.is_empty() {
            return Ok(SearchResults {
                bots: all_bots,
                messages: Vec::new(),
                threads: all_threads,
                thread_messages: Vec::new(),
            });
        }
        let bots: Vec<Bot> = all_bots
            .into_iter()
            .filter(|b| {
                b.name.to_lowercase().contains(&q)
                    || b.description.to_lowercase().contains(&q)
                    || b.last_message_preview.to_lowercase().contains(&q)
            })
            .collect();

        let threads: Vec<Thread> = all_threads
            .into_iter()
            .filter(|t| {
                t.title.to_lowercase().contains(&q)
                    || t.slug.to_lowercase().contains(&q)
                    || t.topic.to_lowercase().contains(&q)
                    || t.last_message_preview.to_lowercase().contains(&q)
            })
            .collect();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let like = format!("%{}%", escape_like(&q));
        let mut stmt = conn
            .prepare(
                "SELECT m.id, m.bot_id, b.name, b.shape, b.color, m.content, m.created_at
                 FROM messages m
                 JOIN bots b ON b.id = m.bot_id
                 WHERE lower(m.content) LIKE ?1 ESCAPE '\\' AND b.hidden = 0
                 ORDER BY m.created_at DESC
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![like], |r| {
                let raw_content: String = r.get(5)?;
                Ok(SearchMessageHit {
                    message_id: r.get(0)?,
                    bot_id: r.get(1)?,
                    bot_name: r.get(2)?,
                    bot_shape: r.get(3)?,
                    bot_color: r.get(4)?,
                    snippet: extract_snippet(&raw_content, &q, 160),
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut messages = Vec::new();
        for r in rows {
            messages.push(r.map_err(|e| e.to_string())?);
        }

        let mut tstmt = conn
            .prepare(
                "SELECT tm.id, tm.thread_id, t.title, t.slug, tm.sender_name, tm.content, tm.created_at
                 FROM thread_messages tm
                 JOIN threads t ON t.id = tm.thread_id
                 WHERE lower(tm.content) LIKE ?1 ESCAPE '\\'
                 ORDER BY tm.created_at DESC
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let trows = tstmt
            .query_map(params![like], |r| {
                let raw_content: String = r.get(5)?;
                Ok(SearchThreadMessageHit {
                    message_id: r.get(0)?,
                    thread_id: r.get(1)?,
                    thread_title: r.get(2)?,
                    thread_slug: r.get(3)?,
                    sender_name: r.get(4)?,
                    snippet: extract_snippet(&raw_content, &q, 160),
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut thread_messages = Vec::new();
        for r in trows {
            thread_messages.push(r.map_err(|e| e.to_string())?);
        }

        Ok(SearchResults {
            bots,
            messages,
            threads,
            thread_messages,
        })
    }

    // ========================================================================
    // Messages Delete
    // ========================================================================

    pub fn delete_message(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM messages WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // ========================================================================
    // Computer Logs CRUD
    // ========================================================================

    fn row_to_computer_log(r: &rusqlite::Row<'_>) -> rusqlite::Result<ComputerLog> {
        Ok(ComputerLog {
            id: r.get(0)?,
            bot_id: r.get(1)?,
            command: r.get(2)?,
            working_dir: r.get(3)?,
            status: r.get(4)?,
            exit_code: r.get(5)?,
            stdout: r.get(6)?,
            stderr: r.get(7)?,
            created_at: r.get(8)?,
            completed_at: r.get(9)?,
        })
    }

    pub fn list_computer_logs(&self, bot_id: &str) -> Result<Vec<ComputerLog>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, command, working_dir, status, exit_code, stdout, stderr, created_at, completed_at
                 FROM computer_logs
                 WHERE bot_id = ?1
                 ORDER BY created_at DESC, rowid DESC
                 LIMIT 50",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![bot_id], Self::row_to_computer_log)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_computer_log(&self, id: &str) -> Result<Option<ComputerLog>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, bot_id, command, working_dir, status, exit_code, stdout, stderr, created_at, completed_at
             FROM computer_logs WHERE id = ?1",
            params![id],
            Self::row_to_computer_log,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn insert_computer_log(
        &self,
        bot_id: &str,
        command: &str,
        working_dir: &str,
        status: &str,
    ) -> Result<ComputerLog, String> {
        let id = format!("clog-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO computer_logs (id, bot_id, command, working_dir, status, exit_code, stdout, stderr, created_at, completed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, '', '', ?6, NULL)",
                params![id, bot_id, command, working_dir, status, now],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(ComputerLog {
            id,
            bot_id: bot_id.to_string(),
            command: command.to_string(),
            working_dir: working_dir.to_string(),
            status: status.to_string(),
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            created_at: now,
            completed_at: None,
        })
    }

    pub fn update_computer_log_result(
        &self,
        id: &str,
        status: &str,
        exit_code: Option<i32>,
        stdout: &str,
        stderr: &str,
    ) -> Result<Option<ComputerLog>, String> {
        let completed_at = if matches!(status, "completed" | "failed" | "rejected") {
            Some(Utc::now().to_rfc3339())
        } else {
            None
        };
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let n = conn
                .execute(
                    "UPDATE computer_logs SET status=?1, exit_code=?2, stdout=?3, stderr=?4, completed_at=?5 WHERE id=?6",
                    params![status, exit_code, stdout, stderr, completed_at, id],
                )
                .map_err(|e| e.to_string())?;
            if n == 0 {
                return Ok(None);
            }
        }
        self.get_computer_log(id)
    }

    pub fn count_pending_computer_approvals(&self, bot_id: Option<&str>) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let count: i64 = if let Some(bid) = bot_id {
            conn.query_row(
                "SELECT COUNT(*) FROM computer_logs WHERE bot_id = ?1 AND status = 'pending_approval'",
                params![bid],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?
        } else {
            conn.query_row(
                "SELECT COUNT(*) FROM computer_logs WHERE status = 'pending_approval'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?
        };
        Ok(count.max(0) as usize)
    }

    // ========================================================================
    // Cloud Computer Usage Sessions CRUD
    // ========================================================================

    pub fn start_cloud_usage_session(
        &self,
        provider: &str,
        machine_type: &str,
        hourly_rate_usd: f64,
    ) -> Result<CloudUsageSession, String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Check if an open session already exists
        let existing: Option<CloudUsageSession> = conn
            .query_row(
                "SELECT id, started_at, stopped_at, provider, machine_type, hourly_rate_usd
                 FROM cloud_usage_sessions
                 WHERE stopped_at IS NULL
                 ORDER BY started_at DESC
                 LIMIT 1",
                [],
                |r| {
                    Ok(CloudUsageSession {
                        id: r.get(0)?,
                        started_at: r.get(1)?,
                        stopped_at: r.get(2)?,
                        provider: r.get(3)?,
                        machine_type: r.get(4)?,
                        hourly_rate_usd: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;

        if let Some(open) = existing {
            if open.provider == provider
                && open.machine_type == machine_type
                && (open.hourly_rate_usd - hourly_rate_usd).abs() < 1e-6
            {
                return Ok(open);
            }
            // Close prior mismatched open session(s) before opening a new one
            conn.execute(
                "UPDATE cloud_usage_sessions SET stopped_at = ?1 WHERE stopped_at IS NULL",
                params![now],
            )
            .map_err(|e| e.to_string())?;
        }

        let id = format!("cuse-{}", Uuid::new_v4());
        conn.execute(
            "INSERT INTO cloud_usage_sessions (id, started_at, stopped_at, provider, machine_type, hourly_rate_usd)
             VALUES (?1, ?2, NULL, ?3, ?4, ?5)",
            params![id, now, provider, machine_type, hourly_rate_usd],
        )
        .map_err(|e| e.to_string())?;

        Ok(CloudUsageSession {
            id,
            started_at: now,
            stopped_at: None,
            provider: provider.to_string(),
            machine_type: machine_type.to_string(),
            hourly_rate_usd,
        })
    }

    pub fn stop_open_cloud_usage_sessions(&self) -> Result<usize, String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute(
                "UPDATE cloud_usage_sessions SET stopped_at = ?1 WHERE stopped_at IS NULL",
                params![now],
            )
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    #[cfg(test)]
    pub fn insert_cloud_usage_session_raw(
        &self,
        started_at: &str,
        stopped_at: Option<&str>,
        provider: &str,
        machine_type: &str,
        hourly_rate_usd: f64,
    ) -> Result<CloudUsageSession, String> {
        let id = format!("cuse-{}", Uuid::new_v4());
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO cloud_usage_sessions (id, started_at, stopped_at, provider, machine_type, hourly_rate_usd)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, started_at, stopped_at, provider, machine_type, hourly_rate_usd],
        )
        .map_err(|e| e.to_string())?;
        Ok(CloudUsageSession {
            id,
            started_at: started_at.to_string(),
            stopped_at: stopped_at.map(|s| s.to_string()),
            provider: provider.to_string(),
            machine_type: machine_type.to_string(),
            hourly_rate_usd,
        })
    }

    pub fn list_cloud_usage_sessions(&self) -> Result<Vec<CloudUsageSession>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, started_at, stopped_at, provider, machine_type, hourly_rate_usd
                 FROM cloud_usage_sessions
                 ORDER BY started_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(CloudUsageSession {
                    id: r.get(0)?,
                    started_at: r.get(1)?,
                    stopped_at: r.get(2)?,
                    provider: r.get(3)?,
                    machine_type: r.get(4)?,
                    hourly_rate_usd: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn compute_month_cloud_usage(
        &self,
        settings: &AppSettings,
        hourly_rate_usd: f64,
        now: DateTime<Utc>,
    ) -> Result<CloudUsageSummary, String> {
        let sessions = self.list_cloud_usage_sessions()?;
        Ok(compute_cloud_usage_summary(
            &sessions,
            now,
            settings.cloud_monthly_budget_usd,
            hourly_rate_usd,
        ))
    }

    // ========================================================================
    // Self-Learning Bot Lessons CRUD
    // ========================================================================

    fn row_to_bot_lesson(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotLesson> {
        Ok(BotLesson {
            id: r.get(0)?,
            bot_id: r.get(1)?,
            project_id: r.get(2)?,
            polarity: r.get(3)?,
            lesson: r.get(4)?,
            category: r.get(5)?,
            source_message_id: r.get(6)?,
            source_thread_id: r.get(7)?,
            source_excerpt: r.get(8)?,
            enabled: r.get::<_, i64>(9)? != 0,
            applied_count: r.get(10)?,
            created_at: r.get(11)?,
            updated_at: r.get(12)?,
        })
    }

    pub fn list_lessons_filtered(
        &self,
        bot_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Result<Vec<BotLesson>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let cleaned_bot_id = bot_id.map(str::trim).filter(|s| !s.is_empty());
        let cleaned_project_id = project_id.map(str::trim).filter(|s| !s.is_empty());
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, project_id, polarity, lesson, category, source_message_id,
                        source_thread_id, source_excerpt, enabled, applied_count,
                        created_at, updated_at
                 FROM bot_lessons
                 ORDER BY updated_at DESC, rowid DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_bot_lesson)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            let item = r.map_err(|e| e.to_string())?;
            if let Some(bid) = cleaned_bot_id {
                if item.bot_id.as_deref().is_some_and(|b| b != bid) {
                    continue;
                }
            }
            if let Some(pid) = cleaned_project_id {
                if item.project_id.as_deref() != Some(pid) {
                    continue;
                }
            }
            out.push(item);
        }
        if cleaned_bot_id.is_some() {
            out.sort_by_key(|l| {
                let bot_rank = if l.bot_id.is_some() { 0 } else { 1 };
                let proj_rank = if l.project_id.is_some() { 0 } else { 1 };
                (bot_rank, proj_rank)
            });
        }
        Ok(out)
    }

    #[cfg(test)]
    pub fn list_active_lessons_for_bot(&self, bot_id: &str) -> Result<Vec<BotLesson>, String> {
        self.list_active_lessons_for_context(bot_id, &[])
    }

    /// Returns enabled lessons matching this bot + active project IDs + global lessons,
    /// strictly excluding lessons scoped to other bots or other projects.
    pub fn list_active_lessons_for_context(
        &self,
        bot_id: &str,
        project_ids: &[String],
    ) -> Result<Vec<BotLesson>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, bot_id, project_id, polarity, lesson, category, source_message_id,
                        source_thread_id, source_excerpt, enabled, applied_count,
                        created_at, updated_at
                 FROM bot_lessons
                 WHERE enabled = 1 AND (bot_id = ?1 OR bot_id IS NULL)
                 ORDER BY updated_at DESC, rowid DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![bot_id], Self::row_to_bot_lesson)
            .map_err(|e| e.to_string())?;
        let active_projects: std::collections::HashSet<&str> = project_ids
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        let mut out = Vec::new();
        for r in rows {
            let item = r.map_err(|e| e.to_string())?;
            if let Some(ref pid) = item.project_id {
                if !active_projects.contains(pid.as_str()) {
                    continue;
                }
            }
            out.push(item);
        }
        // Order: bot+project (0), bot-only (1), project-only (2), global (3), preserving updated_at DESC
        out.sort_by_key(|l| match (l.bot_id.is_some(), l.project_id.is_some()) {
            (true, true) => 0u8,
            (true, false) => 1u8,
            (false, true) => 2u8,
            (false, false) => 3u8,
        });
        Ok(out)
    }

    pub fn create_lesson(&self, req: CreateLessonReq) -> Result<BotLesson, String> {
        let lesson_text = req.lesson.trim().to_string();
        if lesson_text.is_empty() {
            return Err("Lesson text cannot be empty".to_string());
        }
        let bot_id = req
            .bot_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let project_id = req
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let polarity = normalize_polarity(&req.polarity).to_string();
        let category = normalize_category(&req.category);
        let source_message_id = req
            .source_message_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let source_thread_id = req
            .source_thread_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let source_excerpt = req.source_excerpt.trim().chars().take(400).collect::<String>();
        let now = Utc::now().to_rfc3339();
        let item = BotLesson {
            id: format!("lesson-{}", Uuid::new_v4()),
            bot_id,
            project_id,
            polarity,
            lesson: lesson_text,
            category,
            source_message_id,
            source_thread_id,
            source_excerpt,
            enabled: req.enabled,
            applied_count: 0,
            created_at: now.clone(),
            updated_at: now,
        };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO bot_lessons
             (id, bot_id, project_id, polarity, lesson, category, source_message_id, source_thread_id,
              source_excerpt, enabled, applied_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                item.id,
                item.bot_id,
                item.project_id,
                item.polarity,
                item.lesson,
                item.category,
                item.source_message_id,
                item.source_thread_id,
                item.source_excerpt,
                if item.enabled { 1 } else { 0 },
                item.applied_count,
                item.created_at,
                item.updated_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(item)
    }

    pub fn update_lesson(
        &self,
        id: &str,
        req: UpdateLessonReq,
    ) -> Result<Option<BotLesson>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let existing: Option<BotLesson> = conn
            .query_row(
                "SELECT id, bot_id, project_id, polarity, lesson, category, source_message_id,
                        source_thread_id, source_excerpt, enabled, applied_count,
                        created_at, updated_at
                 FROM bot_lessons WHERE id = ?1",
                params![id],
                Self::row_to_bot_lesson,
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(mut item) = existing else {
            return Ok(None);
        };
        if let Some(next_bot_id) = req.bot_id {
            item.bot_id = next_bot_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        if let Some(next_project_id) = req.project_id {
            item.project_id = next_project_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        if let Some(p) = req.polarity {
            item.polarity = normalize_polarity(&p).to_string();
        }
        if let Some(l) = req.lesson {
            let trimmed = l.trim().to_string();
            if trimmed.is_empty() {
                return Err("Lesson text cannot be empty".to_string());
            }
            item.lesson = trimmed;
        }
        if let Some(c) = req.category {
            item.category = normalize_category(&c);
        }
        if let Some(en) = req.enabled {
            item.enabled = en;
        }
        item.updated_at = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE bot_lessons
             SET bot_id = ?1, project_id = ?2, polarity = ?3, lesson = ?4, category = ?5,
                 enabled = ?6, updated_at = ?7
             WHERE id = ?8",
            params![
                item.bot_id,
                item.project_id,
                item.polarity,
                item.lesson,
                item.category,
                if item.enabled { 1 } else { 0 },
                item.updated_at,
                item.id,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(item))
    }

    pub fn delete_lesson(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let changed = conn
            .execute("DELETE FROM bot_lessons WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn increment_lessons_applied(&self, ids: &[String]) -> Result<(), String> {
        if ids.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("UPDATE bot_lessons SET applied_count = applied_count + 1 WHERE id = ?1")
            .map_err(|e| e.to_string())?;
        for id in ids {
            stmt.execute(params![id]).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn compute_eval_summary(
        &self,
        project_id: Option<&str>,
    ) -> Result<Option<EvalSummaryResponse>, String> {
        let cleaned_pid = project_id.map(str::trim).filter(|s| !s.is_empty());
        let project_name = if let Some(pid) = cleaned_pid {
            match self.get_project(pid)? {
                Some(p) => Some(p.name),
                None => return Ok(None),
            }
        } else {
            None
        };

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut thread_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut thread_meta: Vec<(String, String, Option<String>)> = Vec::new();
        if let Some(pid) = cleaned_pid {
            let mut stmt = conn
                .prepare(
                    "SELECT t.id, t.title, t.workflow_json
                     FROM threads t
                     INNER JOIN thread_projects tp ON tp.thread_id = t.id
                     WHERE tp.project_id = ?1",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![pid], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let row = r.map_err(|e| e.to_string())?;
                thread_ids.insert(row.0.clone());
                thread_meta.push(row);
            }
        } else {
            let mut stmt = conn
                .prepare("SELECT id, title, workflow_json FROM threads")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let row = r.map_err(|e| e.to_string())?;
                thread_ids.insert(row.0.clone());
                thread_meta.push(row);
            }
        }

        let mut msg_counts: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT thread_id, COUNT(*) FROM thread_messages GROUP BY thread_id")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (tid, cnt) = r.map_err(|e| e.to_string())?;
                if thread_ids.contains(&tid) {
                    msg_counts.insert(tid, cnt);
                }
            }
        }

        let total_threads = thread_meta.len();
        let total_messages: usize = msg_counts.values().sum();
        let mut regressions: Vec<EvalRegressionItem> = Vec::new();

        for (tid, title, wf_raw) in &thread_meta {
            let stage = extract_workflow_goal_assessment(wf_raw.as_deref())
                .and_then(|v| v.get("stage").and_then(|s| s.as_str()).map(str::to_string))
                .unwrap_or_default();
            let cnt = msg_counts.get(tid).copied().unwrap_or(0);
            if stage.eq_ignore_ascii_case("intake") && cnt > 4 {
                regressions.push(EvalRegressionItem {
                    code: "stuck_in_intake".into(),
                    severity: "warning".into(),
                    entity_id: Some(tid.clone()),
                    message: format!("Thread '{}' is still in intake with {} messages", title, cnt),
                });
            }
        }

        let mut total_decisions = 0usize;
        let mut open_decisions = 0usize;
        let mut resolved_decisions = 0usize;
        {
            let mut stmt = conn
                .prepare("SELECT id, thread_id, title, status FROM thread_decisions")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (did, tid, title, status) = r.map_err(|e| e.to_string())?;
                if !thread_ids.contains(&tid) {
                    continue;
                }
                total_decisions += 1;
                if status.eq_ignore_ascii_case("resolved") {
                    resolved_decisions += 1;
                } else {
                    open_decisions += 1;
                }
                let trimmed = title.trim();
                let malformed = trimmed.len() < 3
                    || trimmed.chars().any(|c| c.is_control())
                    || trimmed.starts_with('{')
                    || trimmed.starts_with('[')
                    || matches!(
                        trimmed.to_ascii_lowercase().as_str(),
                        "tbd" | "n/a" | "na" | "none" | "null" | "untitled" | "todo" | "???"
                    );
                if malformed {
                    regressions.push(EvalRegressionItem {
                        code: "malformed_decision_title".into(),
                        severity: "error".into(),
                        entity_id: Some(did),
                        message: format!("Decision has malformed title: {:?}", title),
                    });
                }
            }
        }

        let mut lessons: Vec<BotLesson> = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT id, bot_id, project_id, polarity, lesson, category, source_message_id,
                            source_thread_id, source_excerpt, enabled, applied_count,
                            created_at, updated_at
                     FROM bot_lessons",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], Self::row_to_bot_lesson)
                .map_err(|e| e.to_string())?;
            for r in rows {
                let item = r.map_err(|e| e.to_string())?;
                if let Some(pid) = cleaned_pid {
                    let matches_project = item.project_id.as_deref() == Some(pid)
                        || item
                            .source_thread_id
                            .as_deref()
                            .is_some_and(|tid| thread_ids.contains(tid));
                    if !matches_project {
                        continue;
                    }
                }
                lessons.push(item);
            }
        }

        let total_lessons = lessons.len();
        let mut active_lessons = 0usize;
        let mut positive_lessons = 0usize;
        let mut negative_lessons = 0usize;
        let mut seen_active: std::collections::HashMap<(String, String, &'static str, String), String> =
            std::collections::HashMap::new();
        for l in &lessons {
            let pol = normalize_polarity(&l.polarity);
            if pol == "positive" {
                positive_lessons += 1;
            } else {
                negative_lessons += 1;
            }
            if l.enabled {
                active_lessons += 1;
                let norm = normalize_lesson_key(&l.lesson);
                if norm.is_empty() {
                    regressions.push(EvalRegressionItem {
                        code: "empty_active_lesson".into(),
                        severity: "error".into(),
                        entity_id: Some(l.id.clone()),
                        message: format!("Active lesson {} has empty text", l.id),
                    });
                } else {
                    let key = (
                        l.bot_id.clone().unwrap_or_default(),
                        l.project_id.clone().unwrap_or_default(),
                        pol,
                        norm,
                    );
                    if let Some(first_id) = seen_active.get(&key) {
                        regressions.push(EvalRegressionItem {
                            code: "duplicate_active_lesson".into(),
                            severity: "warning".into(),
                            entity_id: Some(l.id.clone()),
                            message: format!("Active lesson {} duplicates {}", l.id, first_id),
                        });
                    } else {
                        seen_active.insert(key, l.id.clone());
                    }
                }
            }
        }

        let decision_resolution_rate = if total_decisions == 0 {
            0.0
        } else {
            resolved_decisions as f64 / total_decisions as f64
        };
        let positive_lesson_ratio = if total_lessons == 0 {
            0.0
        } else {
            positive_lessons as f64 / total_lessons as f64
        };

        Ok(Some(EvalSummaryResponse {
            project_id: cleaned_pid.map(str::to_string),
            project_name,
            total_threads,
            total_messages,
            total_decisions,
            open_decisions,
            resolved_decisions,
            decision_resolution_rate,
            total_lessons,
            active_lessons,
            positive_lessons,
            negative_lessons,
            positive_lesson_ratio,
            regressions_count: regressions.len(),
            regressions,
        }))
    }

    // ========================================================================
    // Bot Members CRUD
    // ========================================================================

    pub fn list_bot_members(&self, bot_id: &str) -> Result<Vec<BotMember>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, name, email, role, created_at
                 FROM bot_members
                 WHERE bot_id = ?1
                 ORDER BY created_at DESC, rowid DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![bot_id], |r| {
                Ok(BotMember {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    name: r.get(2)?,
                    email: r.get(3)?,
                    role: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn create_bot_member(&self, bot_id: &str, req: CreateBotMemberReq) -> Result<BotMember, String> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Member name cannot be empty".to_string());
        }
        let email = req.email.trim().to_string();
        let role = match req.role.trim() {
            "manager" => "manager".to_string(),
            _ => "member".to_string(),
        };
        let id = format!("mem-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO bot_members (id, bot_id, name, email, role, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, bot_id, name, email, role, now],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(BotMember {
            id,
            bot_id: bot_id.to_string(),
            name,
            email,
            role,
            created_at: now,
        })
    }

    pub fn update_bot_member(
        &self,
        bot_id: &str,
        member_id: &str,
        role: &str,
    ) -> Result<Option<BotMember>, String> {
        let normalized_role = match role.trim() {
            "manager" => "manager".to_string(),
            _ => "member".to_string(),
        };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute(
                "UPDATE bot_members SET role = ?1 WHERE id = ?2 AND bot_id = ?3",
                params![normalized_role, member_id, bot_id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(None);
        }
        conn.query_row(
            "SELECT id, bot_id, name, email, role, created_at FROM bot_members WHERE id = ?1 AND bot_id = ?2",
            params![member_id, bot_id],
            |r| {
                Ok(BotMember {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    name: r.get(2)?,
                    email: r.get(3)?,
                    role: r.get(4)?,
                    created_at: r.get(5)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn delete_bot_member_for_bot(&self, bot_id: &str, member_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute(
                "DELETE FROM bot_members WHERE id = ?1 AND bot_id = ?2",
                params![member_id, bot_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn teach_task_tx(
        &self,
        bot_id: &str,
        skill_req: CreateSkillReq,
        routine_req: Option<CreateRoutineReq>,
    ) -> Result<TeachTaskResponse, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        let skill_id = format!("skl-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO skills (id, bot_id, name, description, instructions, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
            params![
                skill_id,
                bot_id,
                skill_req.name,
                skill_req.description,
                skill_req.instructions,
                now
            ],
        )
        .map_err(|e| e.to_string())?;

        let skill = Skill {
            id: skill_id,
            bot_id: bot_id.to_string(),
            name: skill_req.name,
            description: skill_req.description,
            instructions: skill_req.instructions,
            enabled: true,
            created_at: now.clone(),
        };

        let routine = if let Some(r_req) = routine_req {
            let rtn_id = format!("rtn-{}", Uuid::new_v4());
            tx.execute(
                "INSERT INTO routines (id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    rtn_id,
                    bot_id,
                    r_req.title,
                    r_req.schedule_label,
                    r_req.prompt,
                    r_req.enabled as i64,
                    r_req.interval_minutes,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
            Some(Routine {
                id: rtn_id,
                bot_id: bot_id.to_string(),
                title: r_req.title,
                schedule_label: r_req.schedule_label,
                prompt: r_req.prompt,
                enabled: r_req.enabled,
                interval_minutes: r_req.interval_minutes,
                last_run_at: None,
                created_at: now,
            })
        } else {
            None
        };

        tx.commit().map_err(|e| e.to_string())?;
        Ok(TeachTaskResponse { skill, routine })
    }

    // ========================================================================
    // Live Updates Polling
    // ========================================================================

    pub fn list_updates_since(&self, since: &str) -> Result<UpdatesResponse, String> {
        let server_time = Utc::now().to_rfc3339();
        let pending_approvals = self.count_pending_computer_approvals(None)?;
        let since_trimmed = since.trim();

        if since_trimmed.is_empty() {
            return Ok(UpdatesResponse {
                server_time,
                updated_bots: self.list_bots()?,
                updated_threads: self.list_threads()?,
                pending_approvals,
                active_runs: Vec::new(),
            });
        }

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut bot_stmt = conn
            .prepare_cached(
                "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                        section, hidden, unread_count, voice, voice_speed, language, computer_status,
                        last_message_preview, last_message_at, created_at, updated_at,
                        role, provider, model, working_dir, antigravity_model, computer_target, code_dir
                 FROM bots
                 WHERE updated_at > ?1
                 ORDER BY pinned DESC, last_message_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let updated_bots: Vec<Bot> = bot_stmt
            .query_map(params![since_trimmed], Self::row_to_bot)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let thr_sql = format!(
            "{THREAD_SELECT_PREFIX} WHERE t.updated_at > ?1 ORDER BY t.pinned DESC, t.last_message_at DESC"
        );
        let mut thr_stmt = conn.prepare_cached(&thr_sql).map_err(|e| e.to_string())?;
        let mut updated_threads: Vec<Thread> = thr_stmt
            .query_map(params![since_trimmed], Self::row_to_thread)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Self::hydrate_threads_conn(&conn, &mut updated_threads)?;

        Ok(UpdatesResponse {
            server_time,
            updated_bots,
            updated_threads,
            pending_approvals,
            active_runs: Vec::new(),
        })
    }

    // ========================================================================
    // Projects CRUD & Workspace Resolution
    // ========================================================================

    fn resolve_workspaces_base_dir(
        workspaces_dir: Option<&str>,
        data_dir: Option<&str>,
    ) -> std::path::PathBuf {
        workspaces_dir
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                data_dir
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|d| std::path::PathBuf::from(d).join("workspaces"))
            })
            .or_else(|| dirs::home_dir().map(|h| h.join("Clankers").join("workspaces")))
            .unwrap_or_else(|| std::path::PathBuf::from("workspaces"))
    }

    fn resolve_or_create_project_path_conn(
        conn: &Connection,
        name: &str,
        requested_path: Option<&str>,
    ) -> Result<String, String> {
        let trimmed = requested_path.map(str::trim).unwrap_or("");
        if !trimmed.is_empty() {
            let expanded = if trimmed == "~" {
                dirs::home_dir().ok_or_else(|| "Unable to resolve home directory".to_string())?
            } else if let Some(rest) = trimmed.strip_prefix("~/") {
                dirs::home_dir()
                    .ok_or_else(|| "Unable to resolve home directory".to_string())?
                    .join(rest)
            } else {
                std::path::PathBuf::from(trimmed)
            };
            if !expanded.is_absolute() {
                return Err("Project path must be an absolute directory path".to_string());
            }
            if !expanded.exists() {
                return Err(format!(
                    "Project directory does not exist: {}",
                    expanded.display()
                ));
            }
            if !expanded.is_dir() {
                return Err("Project path must be a directory, not a file".to_string());
            }
            return Ok(expanded.to_string_lossy().to_string());
        }

        let ws_env = std::env::var("CLANKERS_WORKSPACES_DIR").ok();
        let data_env = std::env::var("CLANKERS_DATA_DIR").ok();
        let base = Self::resolve_workspaces_base_dir(ws_env.as_deref(), data_env.as_deref());

        let base_slug = orchestrator::slugify(name);
        let mut candidate = base.join(&base_slug);
        let mut suffix = 2u32;
        loop {
            let cand_str = candidate.to_string_lossy().to_string();
            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM projects WHERE path = ?1",
                    params![cand_str],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if exists == 0 {
                break;
            }
            candidate = base.join(format!("{}-{}", base_slug, suffix));
            suffix += 1;
        }
        fs::create_dir_all(&candidate).map_err(|e| {
            format!(
                "Failed to create workspace directory {}: {e}",
                candidate.display()
            )
        })?;
        Ok(candidate.to_string_lossy().to_string())
    }

    fn load_team_projects_conn(conn: &Connection, team_id: &str) -> Result<Vec<Project>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT p.id, p.name, p.description, p.path, p.color, p.created_at, p.updated_at
                 FROM team_projects tp
                 INNER JOIN projects p ON p.id = tp.project_id
                 WHERE tp.team_id = ?1
                 ORDER BY tp.added_at ASC, p.name ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![team_id], |r| {
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    path: r.get(3)?,
                    color: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row.map_err(|e| e.to_string())?);
        }
        Ok(projects)
    }

    fn list_thread_projects_conn(
        conn: &Connection,
        thread_id: &str,
    ) -> Result<Vec<Project>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT p.id, p.name, p.description, p.path, p.color, p.created_at, p.updated_at
                 FROM thread_projects tp
                 INNER JOIN projects p ON p.id = tp.project_id
                 WHERE tp.thread_id = ?1
                 ORDER BY tp.added_at ASC, p.name ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![thread_id], |r| {
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    path: r.get(3)?,
                    color: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row.map_err(|e| e.to_string())?);
        }
        Ok(projects)
    }

    pub fn list_projects(&self) -> Result<Vec<Project>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, path, color, created_at, updated_at
                 FROM projects
                 ORDER BY created_at ASC, name ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    path: r.get(3)?,
                    color: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_project(&self, id: &str) -> Result<Option<Project>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, name, description, path, color, created_at, updated_at
             FROM projects WHERE id = ?1",
            params![id],
            |r| {
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    path: r.get(3)?,
                    color: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_project(&self, req: CreateProjectReq) -> Result<Project, String> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Project name cannot be empty".to_string());
        }
        let description = req.description.trim().to_string();
        let color_trimmed = req.color.trim();
        let color = if color_trimmed.is_empty() {
            "#1884fc".to_string()
        } else {
            color_trimmed.to_string()
        };
        let id = format!("proj-{}", Uuid::new_v4());
        let now_str = Utc::now().to_rfc3339();

        let path = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let resolved =
                Self::resolve_or_create_project_path_conn(&conn, &name, req.path.as_deref())?;
            conn.execute(
                "INSERT INTO projects (id, name, description, path, color, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![id, name, description, resolved, color, now_str],
            )
            .map_err(|e| e.to_string())?;
            resolved
        };

        Ok(Project {
            id,
            name,
            description,
            path,
            color,
            created_at: now_str.clone(),
            updated_at: now_str,
        })
    }

    pub fn update_project(
        &self,
        id: &str,
        req: UpdateProjectReq,
    ) -> Result<Option<Project>, String> {
        let existing = match self.get_project(id)? {
            Some(p) => p,
            None => return Ok(None),
        };
        let name = match req.name {
            Some(n) => {
                let t = n.trim().to_string();
                if t.is_empty() {
                    return Err("Project name cannot be empty".to_string());
                }
                t
            }
            None => existing.name,
        };
        let description = match req.description {
            Some(d) => d.trim().to_string(),
            None => existing.description,
        };
        let color = match req.color {
            Some(c) => {
                let t = c.trim();
                if t.is_empty() {
                    existing.color
                } else {
                    t.to_string()
                }
            }
            None => existing.color,
        };
        let now_str = Utc::now().to_rfc3339();

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let path = match req.path {
                Some(ref p) => {
                    Self::resolve_or_create_project_path_conn(&conn, &name, Some(p.as_str()))?
                }
                None => existing.path,
            };
            conn.execute(
                "UPDATE projects SET name = ?1, description = ?2, path = ?3, color = ?4, updated_at = ?5 WHERE id = ?6",
                params![name, description, path, color, now_str, id],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_project(id)
    }

    pub fn delete_project(&self, id: &str) -> Result<bool, String> {
        // Deletes DB metadata and associations only — never deletes user files on disk.
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM projects WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn add_thread_project(
        &self,
        thread_id: &str,
        project_id: &str,
    ) -> Result<Option<(Project, Thread)>, String> {
        if self.get_thread(thread_id)?.is_none() {
            return Ok(None);
        }
        let Some(project) = self.get_project(project_id)? else {
            return Err("Project not found".to_string());
        };
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT OR IGNORE INTO thread_projects (thread_id, project_id, added_at)
                 VALUES (?1, ?2, ?3)",
                params![thread_id, project_id, now],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET updated_at = ?1 WHERE id = ?2",
                params![now, thread_id],
            )
            .map_err(|e| e.to_string())?;
        }
        let updated = self
            .get_thread(thread_id)?
            .ok_or_else(|| "Thread not found".to_string())?;
        Ok(Some((project, updated)))
    }

    pub fn remove_thread_project(
        &self,
        thread_id: &str,
        project_id: &str,
    ) -> Result<Option<Thread>, String> {
        if self.get_thread(thread_id)?.is_none() {
            return Ok(None);
        }
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "DELETE FROM thread_projects WHERE thread_id = ?1 AND project_id = ?2",
                params![thread_id, project_id],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET updated_at = ?1 WHERE id = ?2",
                params![now, thread_id],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_thread(thread_id)
    }

    // ========================================================================
    // Teams CRUD
    // ========================================================================

    fn load_team_members_conn(conn: &Connection, team_id: &str) -> Result<Vec<TeamMember>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT b.id, b.name, b.shape, b.color, b.role
                 FROM team_members tm
                 INNER JOIN bots b ON b.id = tm.bot_id
                 WHERE tm.team_id = ?1
                 ORDER BY tm.added_at ASC, b.name ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![team_id], |r| {
                Ok(TeamMember {
                    bot_id: r.get(0)?,
                    name: r.get(1)?,
                    shape: r.get(2)?,
                    color: r.get(3)?,
                    role: r
                        .get::<_, Option<String>>(4)?
                        .unwrap_or_else(|| "specialist".to_string()),
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn list_teams(&self) -> Result<Vec<Team>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, name, description, color, created_at, updated_at
                 FROM teams
                 ORDER BY created_at ASC, name ASC",
            )
            .map_err(|e| e.to_string())?;
        let mut teams: Vec<Team> = stmt
            .query_map([], |r| {
                Ok(Team {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    color: r.get(3)?,
                    members: Vec::new(),
                    projects: Vec::new(),
                    created_at: r.get(4)?,
                    updated_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        if teams.is_empty() {
            return Ok(teams);
        }

        let mut members_map: std::collections::HashMap<String, Vec<TeamMember>> =
            std::collections::HashMap::with_capacity(teams.len());
        {
            let mut m_stmt = conn
                .prepare_cached(
                    "SELECT tm.team_id, b.id, b.name, b.shape, b.color, b.role
                     FROM team_members tm
                     INNER JOIN bots b ON b.id = tm.bot_id
                     ORDER BY tm.added_at ASC, b.name ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = m_stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        TeamMember {
                            bot_id: r.get(1)?,
                            name: r.get(2)?,
                            shape: r.get(3)?,
                            color: r.get(4)?,
                            role: r
                                .get::<_, Option<String>>(5)?
                                .unwrap_or_else(|| "specialist".to_string()),
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (tid, m) = r.map_err(|e| e.to_string())?;
                members_map.entry(tid).or_default().push(m);
            }
        }

        let mut projs_map: std::collections::HashMap<String, Vec<Project>> =
            std::collections::HashMap::with_capacity(teams.len());
        {
            let mut p_stmt = conn
                .prepare_cached(
                    "SELECT tp.team_id, p.id, p.name, p.description, p.path, p.color, p.created_at, p.updated_at
                     FROM team_projects tp
                     INNER JOIN projects p ON p.id = tp.project_id
                     ORDER BY tp.added_at ASC, p.name ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = p_stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        Project {
                            id: r.get(1)?,
                            name: r.get(2)?,
                            description: r.get(3)?,
                            path: r.get(4)?,
                            color: r.get(5)?,
                            created_at: r.get(6)?,
                            updated_at: r.get(7)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (tid, p) = r.map_err(|e| e.to_string())?;
                projs_map.entry(tid).or_default().push(p);
            }
        }

        for team in &mut teams {
            if let Some(m) = members_map.remove(&team.id) {
                team.members = m;
            }
            if let Some(p) = projs_map.remove(&team.id) {
                team.projects = p;
            }
        }
        Ok(teams)
    }

    pub fn get_team(&self, id: &str) -> Result<Option<Team>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let team_opt: Option<Team> = conn
            .query_row(
                "SELECT id, name, description, color, created_at, updated_at
                 FROM teams WHERE id = ?1",
                params![id],
                |r| {
                    Ok(Team {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        description: r.get(2)?,
                        color: r.get(3)?,
                        members: Vec::new(),
                        projects: Vec::new(),
                        created_at: r.get(4)?,
                        updated_at: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match team_opt {
            Some(mut team) => {
                team.members = Self::load_team_members_conn(&conn, &team.id)?;
                team.projects = Self::load_team_projects_conn(&conn, &team.id)?;
                Ok(Some(team))
            }
            None => Ok(None),
        }
    }

    pub fn create_team(&self, req: CreateTeamReq) -> Result<Team, String> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Team name cannot be empty".to_string());
        }
        let description = req.description.trim().to_string();
        let color_trimmed = req.color.trim();
        let color = if color_trimmed.is_empty() {
            "#1884fc".to_string()
        } else {
            color_trimmed.to_string()
        };
        let id = format!("team-{}", Uuid::new_v4());
        let now = Utc::now();
        let now_str = now.to_rfc3339();

        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO teams (id, name, description, color, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![id, name, description, color, now_str],
            )
            .map_err(|e| e.to_string())?;

            let mut seen = Vec::new();
            for (idx, bid) in req.bot_ids.iter().enumerate() {
                if seen.contains(bid) {
                    continue;
                }
                let exists: i64 = tx
                    .query_row("SELECT COUNT(*) FROM bots WHERE id = ?1", params![bid], |r| r.get(0))
                    .map_err(|e| e.to_string())?;
                if exists == 0 {
                    return Err(format!("Bot '{}' not found", bid));
                }
                seen.push(bid.clone());
                let added_at = (now + Duration::milliseconds(idx as i64)).to_rfc3339();
                tx.execute(
                    "INSERT OR IGNORE INTO team_members (team_id, bot_id, added_at)
                     VALUES (?1, ?2, ?3)",
                    params![id, bid, added_at],
                )
                .map_err(|e| e.to_string())?;
            }

            let mut attached_projects = Vec::new();
            for (idx, pid) in req.project_ids.iter().enumerate() {
                if attached_projects.contains(pid) {
                    continue;
                }
                let exists: i64 = tx
                    .query_row("SELECT COUNT(*) FROM projects WHERE id = ?1", params![pid], |r| {
                        r.get(0)
                    })
                    .unwrap_or(0);
                if exists > 0 {
                    attached_projects.push(pid.clone());
                    let added_at = (now + Duration::milliseconds(idx as i64)).to_rfc3339();
                    tx.execute(
                        "INSERT OR IGNORE INTO team_projects (team_id, project_id, added_at)
                         VALUES (?1, ?2, ?3)",
                        params![id, pid, added_at],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }

            let custom_ws = req
                .workspace_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if custom_ws.is_some() || (attached_projects.is_empty() && req.auto_create_workspace) {
                let resolved_path =
                    Self::resolve_or_create_project_path_conn(&tx, &name, custom_ws)?;
                let proj_id = format!("proj-{}", Uuid::new_v4());
                let proj_desc = if description.is_empty() {
                    format!("Workspace for {}", name)
                } else {
                    description.clone()
                };
                tx.execute(
                    "INSERT INTO projects (id, name, description, path, color, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![proj_id, name, proj_desc, resolved_path, color, now_str],
                )
                .map_err(|e| e.to_string())?;
                tx.execute(
                    "INSERT OR IGNORE INTO team_projects (team_id, project_id, added_at)
                     VALUES (?1, ?2, ?3)",
                    params![id, proj_id, now_str],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }

        self.get_team(&id)?.ok_or_else(|| "Team not found".to_string())
    }

    pub fn update_team(&self, id: &str, req: UpdateTeamReq) -> Result<Option<Team>, String> {
        let existing = match self.get_team(id)? {
            Some(t) => t,
            None => return Ok(None),
        };
        let name = match req.name {
            Some(n) => {
                let trimmed = n.trim().to_string();
                if trimmed.is_empty() {
                    return Err("Team name cannot be empty".to_string());
                }
                trimmed
            }
            None => existing.name,
        };
        let description = match req.description {
            Some(d) => d.trim().to_string(),
            None => existing.description,
        };
        let color = match req.color {
            Some(c) => {
                let trimmed = c.trim();
                if trimmed.is_empty() {
                    existing.color
                } else {
                    trimmed.to_string()
                }
            }
            None => existing.color,
        };

        let now = Utc::now();
        let now_str = now.to_rfc3339();

        {
            let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "UPDATE teams SET name = ?1, description = ?2, color = ?3, updated_at = ?4 WHERE id = ?5",
                params![name, description, color, now_str, id],
            )
            .map_err(|e| e.to_string())?;

            if let Some(bot_ids) = req.bot_ids {
                tx.execute("DELETE FROM team_members WHERE team_id = ?1", params![id])
                    .map_err(|e| e.to_string())?;
                let mut seen = Vec::new();
                for (idx, bid) in bot_ids.iter().enumerate() {
                    if seen.contains(bid) {
                        continue;
                    }
                    let exists: i64 = tx
                        .query_row("SELECT COUNT(*) FROM bots WHERE id = ?1", params![bid], |r| r.get(0))
                        .unwrap_or(0);
                    if exists > 0 {
                        seen.push(bid.clone());
                        let added_at = (now + Duration::milliseconds(idx as i64)).to_rfc3339();
                        tx.execute(
                            "INSERT OR IGNORE INTO team_members (team_id, bot_id, added_at)
                             VALUES (?1, ?2, ?3)",
                            params![id, bid, added_at],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
            }

            if let Some(project_ids) = req.project_ids {
                tx.execute("DELETE FROM team_projects WHERE team_id = ?1", params![id])
                    .map_err(|e| e.to_string())?;
                let mut seen = Vec::new();
                for (idx, pid) in project_ids.iter().enumerate() {
                    if seen.contains(pid) {
                        continue;
                    }
                    let exists: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM projects WHERE id = ?1",
                            params![pid],
                            |r| r.get(0),
                        )
                        .unwrap_or(0);
                    if exists > 0 {
                        seen.push(pid.clone());
                        let added_at = (now + Duration::milliseconds(idx as i64)).to_rfc3339();
                        tx.execute(
                            "INSERT OR IGNORE INTO team_projects (team_id, project_id, added_at)
                             VALUES (?1, ?2, ?3)",
                            params![id, pid, added_at],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
            }

            tx.commit().map_err(|e| e.to_string())?;
        }

        self.get_team(id)
    }

    pub fn delete_team(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM teams WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // ========================================================================
    // Artifacts CRUD
    // ========================================================================

    fn row_to_artifact(r: &rusqlite::Row<'_>) -> rusqlite::Result<Artifact> {
        let kind: String = r.get(6)?;
        let source_type: String = r.get(7)?;
        let preview_token: String = r.get(12)?;
        let preview_url = crate::artifacts::compute_preview_url(&source_type, &kind, &preview_token);
        Ok(Artifact {
            id: r.get(0)?,
            scope_type: r.get(1)?,
            scope_id: r.get(2)?,
            message_id: r.get(3)?,
            created_by_bot_id: r.get(4)?,
            title: r.get(5)?,
            kind,
            source_type,
            url: r.get(8)?,
            file_path: r.get(9)?,
            content: r.get(10)?,
            language: r.get(11)?,
            preview_token,
            preview_url,
            pinned: r.get::<_, i64>(13)? != 0,
            truncated: false,
            file_size: None,
            created_at: r.get(14)?,
            updated_at: r.get(15)?,
        })
    }

    fn load_artifacts_by_message_ids_conn(
        conn: &rusqlite::Connection,
        message_ids: &[String],
    ) -> Result<std::collections::HashMap<String, Vec<Artifact>>, String> {
        let mut map: std::collections::HashMap<String, Vec<Artifact>> =
            std::collections::HashMap::new();
        if message_ids.is_empty() {
            return Ok(map);
        }
        let placeholders: Vec<String> = (1..=message_ids.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "SELECT id, scope_type, scope_id, message_id, created_by_bot_id, title, kind, source_type,
                    url, file_path, content, language, preview_token, pinned, created_at, updated_at
             FROM artifacts
             WHERE message_id IN ({})
             ORDER BY created_at ASC, rowid ASC",
            placeholders.join(", ")
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let param_refs: Vec<&dyn rusqlite::ToSql> = message_ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        let rows = stmt
            .query_map(param_refs.as_slice(), Self::row_to_artifact)
            .map_err(|e| e.to_string())?;
        for row in rows {
            let art = row.map_err(|e| e.to_string())?;
            if let Some(ref mid) = art.message_id {
                map.entry(mid.clone()).or_default().push(art);
            }
        }
        Ok(map)
    }

    pub fn list_artifacts_by_message_ids(
        &self,
        message_ids: &[String],
    ) -> Result<std::collections::HashMap<String, Vec<Artifact>>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        Self::load_artifacts_by_message_ids_conn(&conn, message_ids)
    }

    pub fn create_artifact(&self, req: CreateArtifactReq) -> Result<Artifact, String> {
        let id = format!("art-{}", Uuid::new_v4());
        let preview_token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let now = Utc::now().to_rfc3339();
        let pinned_int: i64 = if req.pinned { 1 } else { 0 };
        let preview_url =
            crate::artifacts::compute_preview_url(&req.source_type, &req.kind, &preview_token);

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO artifacts (
                    id, scope_type, scope_id, message_id, created_by_bot_id, title, kind, source_type,
                    url, file_path, content, language, preview_token, pinned, created_at, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    id,
                    req.scope_type,
                    req.scope_id,
                    req.message_id,
                    req.created_by_bot_id,
                    req.title,
                    req.kind,
                    req.source_type,
                    req.url,
                    req.file_path,
                    req.content,
                    req.language,
                    preview_token,
                    pinned_int,
                    now,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
        }

        let file_size = req.content.as_ref().map(|c| c.len() as u64);
        Ok(Artifact {
            id,
            scope_type: req.scope_type,
            scope_id: req.scope_id,
            message_id: req.message_id,
            created_by_bot_id: req.created_by_bot_id,
            title: req.title,
            kind: req.kind,
            source_type: req.source_type,
            url: req.url,
            file_path: req.file_path,
            content: req.content,
            language: req.language,
            preview_token,
            preview_url,
            pinned: req.pinned,
            truncated: false,
            file_size,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn get_artifact(&self, id: &str) -> Result<Option<Artifact>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, scope_type, scope_id, message_id, created_by_bot_id, title, kind, source_type,
                    url, file_path, content, language, preview_token, pinned, created_at, updated_at
             FROM artifacts WHERE id = ?1",
            params![id],
            Self::row_to_artifact,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn get_artifact_by_preview_token(&self, token: &str) -> Result<Option<Artifact>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, scope_type, scope_id, message_id, created_by_bot_id, title, kind, source_type,
                    url, file_path, content, language, preview_token, pinned, created_at, updated_at
             FROM artifacts WHERE preview_token = ?1",
            params![token],
            Self::row_to_artifact,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_artifacts(
        &self,
        scope_type: Option<&str>,
        scope_id: Option<&str>,
    ) -> Result<Vec<Artifact>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        match (
            scope_type.map(str::trim).filter(|s| !s.is_empty()),
            scope_id.map(str::trim).filter(|s| !s.is_empty()),
        ) {
            (Some(st), Some(sid)) => {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, scope_type, scope_id, message_id, created_by_bot_id, title, kind, source_type,
                                url, file_path, content, language, preview_token, pinned, created_at, updated_at
                         FROM artifacts
                         WHERE scope_type = ?1 AND scope_id = ?2
                         ORDER BY pinned DESC, updated_at DESC, rowid DESC
                         LIMIT 200",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![st, sid], Self::row_to_artifact)
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    out.push(r.map_err(|e| e.to_string())?);
                }
            }
            (Some(st), None) => {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, scope_type, scope_id, message_id, created_by_bot_id, title, kind, source_type,
                                url, file_path, content, language, preview_token, pinned, created_at, updated_at
                         FROM artifacts
                         WHERE scope_type = ?1
                         ORDER BY pinned DESC, updated_at DESC, rowid DESC
                         LIMIT 200",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![st], Self::row_to_artifact)
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    out.push(r.map_err(|e| e.to_string())?);
                }
            }
            _ => {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, scope_type, scope_id, message_id, created_by_bot_id, title, kind, source_type,
                                url, file_path, content, language, preview_token, pinned, created_at, updated_at
                         FROM artifacts
                         ORDER BY pinned DESC, updated_at DESC, rowid DESC
                         LIMIT 200",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], Self::row_to_artifact)
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    out.push(r.map_err(|e| e.to_string())?);
                }
            }
        }
        Ok(out)
    }

    pub fn attach_artifacts_to_message(
        &self,
        artifact_ids: &[String],
        message_id: &str,
    ) -> Result<Vec<Artifact>, String> {
        if artifact_ids.is_empty() {
            return Ok(Vec::new());
        }
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            for art_id in artifact_ids {
                conn.execute(
                    "UPDATE artifacts SET message_id = ?1, updated_at = ?2 WHERE id = ?3",
                    params![message_id, now, art_id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        let map = self.list_artifacts_by_message_ids(&[message_id.to_string()])?;
        Ok(map.get(message_id).cloned().unwrap_or_default())
    }

    pub fn delete_artifact(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM artifacts WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // ========================================================================
    // Durable Agent Runs Persistence
    // ========================================================================

    fn row_to_agent_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentRunRecord> {
        Ok(AgentRunRecord {
            id: row.get(0)?,
            scope_type: row.get(1)?,
            scope_id: row.get(2)?,
            status: row.get(3)?,
            trigger_message_id: row.get(4)?,
            state_json: row.get(5)?,
            active_bot_id: row.get(6)?,
            active_bot_name: row.get(7)?,
            active_activity: row.get(8)?,
            partial_output: row.get(9)?,
            attempt_count: row.get(10)?,
            last_error: row.get(11)?,
            created_at: row.get(12)?,
            updated_at: row.get(13)?,
            completed_at: row.get(14)?,
        })
    }

    pub fn create_agent_run(
        &self,
        scope_type: &str,
        scope_id: &str,
        trigger_message_id: Option<&str>,
        state_json: &str,
    ) -> Result<AgentRunRecord, String> {
        let id = format!("run-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO agent_runs (
                    id, scope_type, scope_id, status, trigger_message_id, state_json,
                    active_bot_id, active_bot_name, active_activity, partial_output,
                    attempt_count, last_error, created_at, updated_at, completed_at
                 ) VALUES (?1, ?2, ?3, 'running', ?4, ?5, NULL, NULL, NULL, '', 0, NULL, ?6, ?7, NULL)",
                params![id, scope_type, scope_id, trigger_message_id, state_json, now, now],
            )
            .map_err(|e| format!("create_agent_run: {e}"))?;
        }
        Ok(AgentRunRecord {
            id,
            scope_type: scope_type.to_string(),
            scope_id: scope_id.to_string(),
            status: "running".to_string(),
            trigger_message_id: trigger_message_id.map(|s| s.to_string()),
            state_json: state_json.to_string(),
            active_bot_id: None,
            active_bot_name: None,
            active_activity: None,
            partial_output: String::new(),
            attempt_count: 0,
            last_error: None,
            created_at: now.clone(),
            updated_at: now,
            completed_at: None,
        })
    }

    #[cfg(test)]
    pub fn get_agent_run(&self, id: &str) -> Result<Option<AgentRunRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, scope_type, scope_id, status, trigger_message_id, state_json,
                    active_bot_id, active_bot_name, active_activity, partial_output,
                    attempt_count, last_error, created_at, updated_at, completed_at
             FROM agent_runs
             WHERE id = ?1",
            params![id],
            Self::row_to_agent_run,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn list_running_agent_runs(&self) -> Result<Vec<AgentRunRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, scope_type, scope_id, status, trigger_message_id, state_json,
                        active_bot_id, active_bot_name, active_activity, partial_output,
                        attempt_count, last_error, created_at, updated_at, completed_at
                 FROM agent_runs
                 WHERE status = 'running'
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::row_to_agent_run)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn update_agent_run_checkpoint(
        &self,
        id: &str,
        state_json: &str,
        active_bot_id: Option<&str>,
        active_bot_name: Option<&str>,
        active_activity: Option<&str>,
        partial_output: &str,
    ) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE agent_runs
             SET state_json = ?1,
                 active_bot_id = ?2,
                 active_bot_name = ?3,
                 active_activity = ?4,
                 partial_output = ?5,
                 updated_at = ?6
             WHERE id = ?7",
            params![
                state_json,
                active_bot_id,
                active_bot_name,
                active_activity,
                partial_output,
                now,
                id
            ],
        )
        .map_err(|e| format!("update_agent_run_checkpoint: {e}"))?;
        Ok(())
    }

    pub fn update_agent_run_partial_output(
        &self,
        id: &str,
        partial_output: &str,
    ) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE agent_runs SET partial_output = ?1, updated_at = ?2 WHERE id = ?3",
            params![partial_output, now, id],
        )
        .map_err(|e| format!("update_agent_run_partial_output: {e}"))?;
        Ok(())
    }

    pub fn increment_agent_run_attempt(&self, id: &str) -> Result<i64, String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE agent_runs
             SET attempt_count = attempt_count + 1, updated_at = ?1
             WHERE id = ?2",
            params![now, id],
        )
        .map_err(|e| format!("increment_agent_run_attempt: {e}"))?;
        let attempt: i64 = conn
            .query_row(
                "SELECT attempt_count FROM agent_runs WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(attempt)
    }

    pub fn finish_agent_run(
        &self,
        id: &str,
        status: &str,
        last_error: Option<&str>,
    ) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE agent_runs
             SET status = ?1,
                 active_bot_id = NULL,
                 active_bot_name = NULL,
                 active_activity = NULL,
                 last_error = ?2,
                 updated_at = ?3,
                 completed_at = ?4
             WHERE id = ?5",
            params![status, last_error, now, now, id],
        )
        .map_err(|e| format!("finish_agent_run: {e}"))?;
        Ok(())
    }

    pub fn cancel_running_runs_for_scope(
        &self,
        scope_type: &str,
        scope_id: &str,
    ) -> Result<usize, String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute(
                "UPDATE agent_runs
                 SET status = 'cancelled',
                     active_bot_id = NULL,
                     active_bot_name = NULL,
                     active_activity = NULL,
                     updated_at = ?1,
                     completed_at = ?2
                 WHERE scope_type = ?3 AND scope_id = ?4 AND status = 'running'",
                params![now, now, scope_type, scope_id],
            )
            .map_err(|e| format!("cancel_running_runs_for_scope: {e}"))?;
        Ok(n)
    }

    pub fn delete_agent_runs_for_scope(
        &self,
        scope_type: &str,
        scope_id: &str,
    ) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute(
                "DELETE FROM agent_runs WHERE scope_type = ?1 AND scope_id = ?2",
                params![scope_type, scope_id],
            )
            .map_err(|e| format!("delete_agent_runs_for_scope: {e}"))?;
        Ok(n)
    }

    pub fn wal_checkpoint_passive(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")
            .map_err(|e| format!("wal_checkpoint_passive: {e}"))
    }

    // ========================================================================
    // Global Action Cards & Agent Tasks Queries
    // ========================================================================

    pub fn list_global_action_cards(&self, limit: usize) -> Result<Vec<ActionCardItem>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut cards = Vec::new();
        let cap = limit.max(1) as i64;

        // 1. Decisions across all non-archived top-level threads (open first, then recent resolved)
        {
            // Batch-load first/lead participant per thread once instead of 4x correlated subqueries per row
            let mut lead_map: std::collections::HashMap<
                String,
                (String, String, Option<String>, Option<String>),
            > = std::collections::HashMap::new();
            {
                let mut lp_stmt = conn
                    .prepare_cached(
                        "SELECT tp.thread_id, tp.bot_id, b.name, b.shape, b.color
                         FROM thread_participants tp
                         JOIN bots b ON b.id = tp.bot_id
                         ORDER BY tp.is_lead DESC, tp.joined_at ASC",
                    )
                    .map_err(|e| e.to_string())?;
                let lp_rows = lp_stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, Option<String>>(3)?,
                            r.get::<_, Option<String>>(4)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                for r in lp_rows {
                    let (tid, bid, name, shape, color) = r.map_err(|e| e.to_string())?;
                    lead_map.entry(tid).or_insert((bid, name, shape, color));
                }
            }

            let mut stmt = conn
                .prepare_cached(
                    "SELECT d.id, d.thread_id, t.slug, t.title, d.source_message_id, d.sub_thread_id,
                            d.side_thread_id, d.title, d.summary, d.status, d.resolution,
                            d.created_at, d.updated_at,
                            src.sender_bot_id, src.sender_name, src.sender_shape, src.sender_color,
                            CASE
                                WHEN d.sub_thread_id IS NOT NULL THEN
                                    (SELECT COUNT(*) FROM thread_messages sm WHERE sm.thread_id = d.sub_thread_id AND sm.sender_type != 'system')
                                ELSE 0
                            END AS reply_count
                     FROM thread_decisions d
                     JOIN threads t ON t.id = d.thread_id
                     LEFT JOIN thread_messages src ON src.id = d.source_message_id
                     WHERE t.parent_thread_id IS NULL AND t.status != 'archived'
                     ORDER BY CASE WHEN d.status = 'open' THEN 0 ELSE 1 END ASC, d.updated_at DESC
                     LIMIT ?1",
                )
                .map_err(|e| format!("list_global_action_cards decisions: {e}"))?;

            let rows = stmt
                .query_map(params![cap], |r| {
                    let dec_id: String = r.get(0)?;
                    let thread_id: String = r.get(1)?;
                    let status: String = r.get(9)?;
                    let raw_title: String = r.get(7)?;
                    let raw_content: String = r.get(8)?;
                    let raw_res: String = r.get(10)?;
                    let src_bot_id: Option<String> = r.get(13)?;
                    let src_name: Option<String> = r.get(14)?;
                    let src_shape: Option<String> = r.get(15)?;
                    let src_color: Option<String> = r.get(16)?;
                    let lead = lead_map.get(&thread_id);
                    Ok(ActionCardItem {
                        id: format!("dec:{dec_id}"),
                        kind: "decision".to_string(),
                        thread_id,
                        thread_slug: r.get(2)?,
                        thread_title: r.get(3)?,
                        decision_id: Some(dec_id),
                        message_id: r.get(4)?,
                        sub_thread_id: r.get(5)?,
                        side_thread_id: r.get(6)?,
                        title: orchestrator::strip_acp_activity_markers(&raw_title),
                        content: orchestrator::strip_acp_activity_markers(&raw_content),
                        resolved: status == "resolved",
                        status,
                        resolution: orchestrator::strip_acp_activity_markers(&raw_res),
                        created_at: r.get(11)?,
                        updated_at: r.get(12)?,
                        sender_bot_id: src_bot_id.or_else(|| lead.map(|l| l.0.clone())),
                        sender_name: src_name
                            .or_else(|| lead.map(|l| l.1.clone()))
                            .unwrap_or_else(|| "Tech Lead".to_string()),
                        sender_shape: src_shape.or_else(|| lead.and_then(|l| l.2.clone())),
                        sender_color: src_color.or_else(|| lead.and_then(|l| l.3.clone())),
                        reply_count: r.get(17)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for row in rows {
                cards.push(row.map_err(|e| e.to_string())?);
            }
        }

        // 2. Recent status updates and summaries across non-archived top-level threads
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT m.id, m.thread_id, t.slug, t.title, m.sender_bot_id, m.sender_name,
                            m.sender_shape, m.sender_color, m.content, m.metadata_json, m.created_at,
                            (SELECT st.id FROM threads st WHERE st.parent_message_id = m.id AND st.decision_id IS NULL LIMIT 1) AS side_thread_id,
                            (SELECT COUNT(*) FROM thread_messages sm JOIN threads st2 ON st2.id = sm.thread_id
                             WHERE st2.parent_message_id = m.id AND st2.decision_id IS NULL AND sm.sender_type != 'system') AS reply_count
                     FROM thread_messages m
                     JOIN threads t ON t.id = m.thread_id
                     WHERE t.parent_thread_id IS NULL
                       AND t.status != 'archived'
                       AND m.metadata_json IS NOT NULL
                     ORDER BY m.created_at DESC
                     LIMIT ?1",
                )
                .map_err(|e| format!("list_global_action_cards messages: {e}"))?;

            let rows = stmt
                .query_map(params![cap * 2], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, i64>(12)?,
                    ))
                })
                .map_err(|e| e.to_string())?;

            let mut count = 0usize;
            for row in rows {
                if count >= limit {
                    break;
                }
                let (
                    msg_id,
                    thread_id,
                    thread_slug,
                    thread_title,
                    sender_bot_id,
                    sender_name,
                    sender_shape,
                    sender_color,
                    content,
                    meta_raw,
                    created_at,
                    side_thread_id,
                    reply_count,
                ) = row.map_err(|e| e.to_string())?;
                let meta: serde_json::Value = meta_raw
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(serde_json::Value::Null);
                let kind_str = meta
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if kind_str != "status_update" && kind_str != "summary" {
                    continue;
                }
                let status = meta
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("completed")
                    .to_string();
                if kind_str == "status_update" && status != "blocked" && status != "failed" {
                    continue;
                }
                let card_kind = if kind_str == "summary" {
                    "outcome".to_string()
                } else {
                    "status".to_string()
                };
                let title = meta
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(orchestrator::strip_acp_activity_markers)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if card_kind == "outcome" {
                            format!("{} summary", sender_name)
                        } else if status == "blocked" {
                            format!("{} blocked", sender_name)
                        } else {
                            format!("{} failed", sender_name)
                        }
                    });
                let body = meta
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .map(orchestrator::strip_acp_activity_markers)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| orchestrator::strip_acp_activity_markers(&content));
                if body.trim().is_empty() {
                    continue;
                }

                cards.push(ActionCardItem {
                    id: format!("msg:{msg_id}"),
                    kind: card_kind,
                    thread_id,
                    thread_slug,
                    thread_title,
                    decision_id: None,
                    message_id: Some(msg_id),
                    sub_thread_id: None,
                    side_thread_id,
                    title,
                    content: body,
                    status,
                    resolved: false,
                    resolution: String::new(),
                    reply_count,
                    sender_bot_id,
                    sender_name,
                    sender_shape,
                    sender_color,
                    created_at: created_at.clone(),
                    updated_at: created_at,
                });
                count += 1;
            }
        }

        Ok(cards)
    }

    pub fn list_global_agent_tasks(&self, limit: usize) -> Result<Vec<AgentTaskItem>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT m.id, m.sender_bot_id, m.thread_id, t.slug, t.title, m.content,
                        m.metadata_json, m.created_at
                 FROM thread_messages m
                 JOIN threads t ON t.id = m.thread_id
                 WHERE t.parent_thread_id IS NULL
                   AND t.status != 'archived'
                   AND m.sender_bot_id IS NOT NULL
                   AND m.metadata_json IS NOT NULL
                 ORDER BY m.created_at DESC
                 LIMIT ?1",
            )
            .map_err(|e| format!("list_global_agent_tasks: {e}"))?;

        let cap = (limit.max(1) * 2) as i64;
        let raw_rows = stmt
            .query_map(params![cap], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        // Build lookup for live decision statuses
        let mut dec_status_map = std::collections::HashMap::<String, String>::new();
        {
            let mut dec_stmt = conn
                .prepare("SELECT id, status FROM thread_decisions")
                .map_err(|e| e.to_string())?;
            let dec_rows = dec_stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            for dr in dec_rows {
                if let Ok((did, st)) = dr {
                    dec_status_map.insert(did, st);
                }
            }
        }

        let mut out = Vec::new();
        for row in raw_rows {
            if out.len() >= limit {
                break;
            }
            let (msg_id, bot_id, thread_id, thread_slug, thread_title, content, meta_raw, created_at) =
                row.map_err(|e| e.to_string())?;
            let Ok(meta) = serde_json::from_str::<serde_json::Value>(&meta_raw) else {
                continue;
            };
            let kind = meta.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            match kind {
                "handoff_pickup" => {
                    let raw_status = meta
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("completed");
                    let status = match raw_status {
                        "in_progress" => "in_progress",
                        "blocked" => "needs_input",
                        "failed" | "cancelled" => "failed",
                        _ => "done",
                    }
                    .to_string();
                    let task_summary = meta
                        .get("task_summary")
                        .and_then(|v| v.as_str())
                        .map(orchestrator::strip_acp_activity_markers)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            let c = orchestrator::strip_acp_activity_markers(&content);
                            if c.is_empty() { "Working on task".to_string() } else { c }
                        });
                    let outcome = meta
                        .get("outcome_summary")
                        .and_then(|v| v.as_str())
                        .map(orchestrator::strip_acp_activity_markers)
                        .filter(|s| !s.is_empty());
                    let summary = if status != "in_progress" {
                        outcome.clone().unwrap_or_else(|| task_summary.clone())
                    } else {
                        task_summary.clone()
                    };
                    let detail = outcome.unwrap_or_else(|| {
                        let c = orchestrator::strip_acp_activity_markers(&content);
                        if c.is_empty() { task_summary.clone() } else { c }
                    });
                    out.push(AgentTaskItem {
                        id: format!("task:{msg_id}"),
                        bot_id,
                        thread_id,
                        thread_slug,
                        thread_title,
                        status,
                        title: task_summary,
                        summary,
                        detail,
                        decision_id: None,
                        message_id: Some(msg_id),
                        created_at,
                    });
                }
                "decision_needed" => {
                    let dec_id = meta
                        .get("decision_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let live_dec_status = dec_id
                        .as_deref()
                        .and_then(|id| dec_status_map.get(id))
                        .map(String::as_str)
                        .or_else(|| meta.get("status").and_then(|v| v.as_str()))
                        .unwrap_or("open");
                    let status = if live_dec_status == "resolved" {
                        "done".to_string()
                    } else {
                        "needs_input".to_string()
                    };
                    let title = meta
                        .get("decision_title")
                        .and_then(|v| v.as_str())
                        .map(orchestrator::strip_acp_activity_markers)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| orchestrator::strip_acp_activity_markers(&content));
                    let summary = meta
                        .get("summary")
                        .and_then(|v| v.as_str())
                        .map(orchestrator::strip_acp_activity_markers)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| orchestrator::strip_acp_activity_markers(&content));
                    out.push(AgentTaskItem {
                        id: format!("task:{msg_id}"),
                        bot_id,
                        thread_id,
                        thread_slug,
                        thread_title,
                        status,
                        title,
                        summary: summary.clone(),
                        detail: summary,
                        decision_id: dec_id,
                        message_id: Some(msg_id),
                        created_at,
                    });
                }
                "status_update" => {
                    let raw_status = meta
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("completed");
                    let status = match raw_status {
                        "in_progress" => "in_progress",
                        "blocked" => "needs_input",
                        "failed" => "failed",
                        _ => "done",
                    }
                    .to_string();
                    let summary = meta
                        .get("summary")
                        .and_then(|v| v.as_str())
                        .map(orchestrator::strip_acp_activity_markers)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| orchestrator::strip_acp_activity_markers(&content));
                    if summary.is_empty() {
                        continue;
                    }
                    let title: String = if summary.chars().count() > 72 {
                        let cut: String = summary.chars().take(71).collect();
                        format!("{}…", cut.trim_end())
                    } else {
                        summary.clone()
                    };
                    out.push(AgentTaskItem {
                        id: format!("task:{msg_id}"),
                        bot_id,
                        thread_id,
                        thread_slug,
                        thread_title,
                        status,
                        title,
                        summary: summary.clone(),
                        detail: summary,
                        decision_id: None,
                        message_id: Some(msg_id),
                        created_at,
                    });
                }
                _ => {}
            }
        }

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_seed_and_crud() {
        let db = Database::open_in_memory().unwrap();
        let bots = db.list_bots().unwrap();
        // 4 persona bots: Tech Lead, Builder, QA Reviewer, Researcher (Chief of Staff removed)
        assert_eq!(bots.len(), 4);
        assert!(!bots.iter().any(|b| b.id == "bot-chief-of-staff"));
        assert!(bots.iter().any(|b| {
            b.id == "bot-tech-lead"
                && b.name == "Tech Lead"
                && b.provider.is_none()
                && b.model.is_none()
        }));
        assert!(bots.iter().any(|b| {
            b.id == "bot-builder"
                && b.name == "Builder"
                && b.provider.is_none()
                && b.model.is_none()
        }));
        assert!(bots.iter().any(|b| {
            b.id == "bot-qa-reviewer"
                && b.name == "QA Reviewer"
                && b.provider.is_none()
                && b.model.is_none()
        }));
        assert!(bots.iter().any(|b| {
            b.id == "bot-researcher"
                && b.name == "Researcher"
                && b.provider.is_none()
                && b.model.is_none()
        }));

        let created = db
            .create_bot(CreateBotReq {
                name: "Test Bot".into(),
                shape: "pentagon".into(),
                color: "#fc2c3e".into(),
                description: "Testing".into(),
                system_prompt: String::new(),
                role: None,
                provider: Some("claude_code".into()),
                model: Some("claude-sonnet-4-6".into()),
                working_dir: Some("/tmp".into()),
                antigravity_model: None,
            })
            .unwrap();
        assert_eq!(created.name, "Test Bot");
        assert_eq!(created.provider.as_deref(), Some("claude_code"));

        let msg = db
            .insert_message(&created.id, "user", "Say hi in 3 words", None, vec![], None, false)
            .unwrap();
        let reacted = db.toggle_reaction(&msg.id, "👍").unwrap().unwrap();
        assert_eq!(reacted.reactions.len(), 1);
        let unreacted = db.toggle_reaction(&msg.id, "👍").unwrap().unwrap();
        assert!(unreacted.reactions.is_empty());

        let search = db.search("3 words").unwrap();
        assert_eq!(search.messages.len(), 1);

        assert!(db.delete_bot(&created.id).unwrap());
        assert!(db.get_bot(&created.id).unwrap().is_none());
    }

    #[test]
    fn test_v1_to_v2_migration_idempotent() {
        // Simulate a v1 database without new columns or threads tables
        let tmp = std::env::temp_dir().join(format!("clankers-mig-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE bots (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, shape TEXT NOT NULL, color TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '', system_prompt TEXT NOT NULL DEFAULT '',
                is_private INTEGER NOT NULL DEFAULT 1, pinned INTEGER NOT NULL DEFAULT 0,
                section TEXT, hidden INTEGER NOT NULL DEFAULT 0, unread_count INTEGER NOT NULL DEFAULT 0,
                voice TEXT NOT NULL DEFAULT 'Liora', voice_speed TEXT NOT NULL DEFAULT '1.0x',
                language TEXT NOT NULL DEFAULT 'Auto-detect', computer_status TEXT NOT NULL DEFAULT 'asleep',
                last_message_preview TEXT NOT NULL DEFAULT '', last_message_at TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE TABLE messages (
                id TEXT PRIMARY KEY, bot_id TEXT NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL,
                reply_to_id TEXT, attachments_json TEXT NOT NULL DEFAULT '[]', card_json TEXT,
                reactions_json TEXT NOT NULL DEFAULT '[]', request_id TEXT NOT NULL, created_at TEXT NOT NULL
            );
            CREATE TABLE connectors (
                id TEXT PRIMARY KEY, bot_id TEXT, app_id TEXT NOT NULL, name TEXT NOT NULL,
                subtitle TEXT NOT NULL DEFAULT '', category TEXT NOT NULL DEFAULT 'Productivity',
                icon_key TEXT NOT NULL DEFAULT 'app', connected INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL);
            INSERT INTO bots (id, name, shape, color, last_message_at, created_at, updated_at)
            VALUES ('bot-legacy', 'Legacy Bot', 'circle', '#1884fc', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            INSERT INTO settings (key, value_json)
            VALUES ('app', '{\"user_name\":\"Leon\",\"user_email\":\"l@e.com\",\"user_initials\":\"L\",\"theme\":\"Light\",\"accent\":\"Bot color\",\"language\":\"en\",\"spellcheck\":true,\"send_with_cmd_enter\":false,\"microphone\":\"Default\",\"hardware_acceleration\":true,\"execution_mode\":\"Ask\",\"route_traffic\":true,\"read_texts\":false,\"send_texts\":false,\"provider\":\"local_smart\",\"model\":\"grok-3-mini\",\"api_key\":\"\",\"base_url\":\"\",\"weekly_usage_pct\":1,\"messages_sent\":1}');"
        ).unwrap();

        let db = Database {
            conn: Arc::new(Mutex::new(conn)),
            bots_dir: tmp.join("bots"),
            attachments_dir: tmp,
            secret_key: [7u8; 32],
        };
        db.init_schema().unwrap();
        db.ensure_v2_seed().unwrap();
        // Run a second time to verify idempotency
        db.ensure_v2_seed().unwrap();

        let bots = db.list_bots().unwrap();
        assert_eq!(bots.len(), 3); // legacy + Tech Lead + Builder
        let threads = db.list_threads().unwrap();
        assert_eq!(threads.len(), 2);

        // Old v1 settings JSON must deserialize cleanly with new defaults
        let settings = db.get_settings().unwrap();
        assert_eq!(settings.antigravity_cli_path, "agy");
        assert_eq!(settings.antigravity_model, "neon");
        assert_eq!(settings.antigravity_permission_mode, "default");
    }

    #[test]
    fn test_threads_crud_participants_reactions_and_search() {
        let db = Database::open_in_memory().unwrap();
        let initial_threads = db.list_threads().unwrap();
        assert_eq!(initial_threads.len(), 2);

        let created = db
            .create_thread(CreateThreadReq {
                title: "API Reliability".into(),
                slug: None,
                topic: Some("Investigate 502 spikes".into()),
                participant_ids: vec!["bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: Some("bot-qa-reviewer".into()),
                origin_message_id: None,
                initial_message: Some("Thread created for API reliability.".into()),
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert_eq!(created.slug, "api-reliability");
        assert_eq!(created.participants.len(), 2);

        let (added_p, updated_t) = db
            .add_thread_participant(&created.id, "bot-tech-lead", false)
            .unwrap()
            .unwrap();
        assert_eq!(added_p.bot_id, "bot-tech-lead");
        assert_eq!(updated_t.participants.len(), 3);

        let msg = db
            .insert_thread_message(
                &created.id,
                "user",
                None,
                "Leon Dixon",
                None,
                None,
                None,
                "Check the upstream timeout config please",
                None,
                vec!["bot-builder".into()],
                vec![],
                None,
                false,
            )
            .unwrap();

        let reacted = db.toggle_thread_reaction(&msg.id, "🔥").unwrap().unwrap();
        assert_eq!(reacted.reactions.len(), 1);
        let unreacted = db.toggle_thread_reaction(&msg.id, "🔥").unwrap().unwrap();
        assert!(unreacted.reactions.is_empty());

        let search = db.search("upstream timeout").unwrap();
        assert_eq!(search.thread_messages.len(), 1);
        assert_eq!(search.thread_messages[0].thread_slug, "api-reliability");

        let tsearch = db.search("reliability").unwrap();
        assert!(tsearch.threads.iter().any(|t| t.id == created.id));

        let after_rm = db
            .remove_thread_participant(&created.id, "bot-tech-lead")
            .unwrap()
            .unwrap();
        assert_eq!(after_rm.participants.len(), 2);

        assert!(db.delete_thread(&created.id).unwrap());
        assert!(db.get_thread(&created.id).unwrap().is_none());
    }

    #[test]
    fn test_routines_skills_connectors_vault() {
        let db = Database::open_in_memory().unwrap();
        let bot = db.list_bots().unwrap().remove(0);

        let r = db
            .create_routine(
                &bot.id,
                CreateRoutineReq {
                    title: "Morning check".into(),
                    schedule_label: "Daily 9:00 AM".into(),
                    prompt: "Summarize updates".into(),
                    enabled: true,
                    interval_minutes: 1440,
                },
            )
            .unwrap();
        assert!(r.enabled);
        let r2 = db
            .update_routine(
                &r.id,
                UpdateRoutineReq {
                    title: None,
                    schedule_label: None,
                    prompt: None,
                    enabled: Some(false),
                    interval_minutes: None,
                },
            )
            .unwrap()
            .unwrap();
        assert!(!r2.enabled);

        let s = db
            .create_skill(
                &bot.id,
                CreateSkillReq {
                    name: "Code Review".into(),
                    description: "Checks PR diffs".into(),
                    instructions: "Be concise".into(),
                },
            )
            .unwrap();
        assert_eq!(db.list_skills(&bot.id).unwrap().len(), 1);
        assert!(db.delete_skill(&s.id).unwrap());

        let conns = db.list_connectors(None).unwrap();
        assert!(conns.len() >= 15);
        let toggled = db.toggle_connector(&conns[0].id).unwrap().unwrap();
        assert_ne!(toggled.connected, conns[0].connected);

        let v = db
            .create_vault(CreateVaultReq {
                bot_id: Some(bot.id.clone()),
                label: "Staging".into(),
                url: "https://staging.example.com".into(),
                username: "qa@example.com".into(),
                password: "secret".into(),
            })
            .unwrap();
        assert_eq!(db.list_vault(Some(&bot.id)).unwrap().len(), 1);
        assert!(db.delete_vault(&v.id).unwrap());
    }

    #[test]
    fn test_bot_members_hidden_bots_and_updates_since() {
        let db = Database::open_in_memory().unwrap();
        let visible_before = db.list_bots_with_hidden(false).unwrap();
        let bot = visible_before[0].clone();

        // Hide bot and verify list_bots_with_hidden
        db.update_bot(
            &bot.id,
            UpdateBotReq {
                hidden: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let visible_after = db.list_bots_with_hidden(false).unwrap();
        let all_after = db.list_bots_with_hidden(true).unwrap();
        assert_eq!(visible_after.len(), visible_before.len() - 1);
        assert_eq!(all_after.len(), visible_before.len());
        assert!(all_after.iter().any(|b| b.id == bot.id && b.hidden));

        // Bot members CRUD
        let member = db
            .create_bot_member(
                &bot.id,
                CreateBotMemberReq {
                    name: "Alice".into(),
                    email: "alice@example.com".into(),
                    role: "manager".into(),
                },
            )
            .unwrap();
        assert_eq!(member.role, "manager");
        let members = db.list_bot_members(&bot.id).unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].name, "Alice");
        assert!(db.delete_bot_member_for_bot(&bot.id, &member.id).unwrap());
        assert!(db.list_bot_members(&bot.id).unwrap().is_empty());

        // list_updates_since
        let past = "2000-01-01T00:00:00Z";
        let updates = db.list_updates_since(past).unwrap();
        assert!(!updates.updated_bots.is_empty());
        assert!(!updates.updated_threads.is_empty());

        let future = "2099-01-01T00:00:00Z";
        let empty_updates = db.list_updates_since(future).unwrap();
        assert!(empty_updates.updated_bots.is_empty());
        assert!(empty_updates.updated_threads.is_empty());
    }

    #[test]
    fn test_encryption_at_rest_and_backwards_compat() {
        let key = [42u8; 32];
        let enc = encrypt_secret(&key, "super-secret-api-key").unwrap();
        assert!(enc.starts_with("enc:v1:"));
        assert!(!enc.contains("super-secret-api-key"));
        assert_eq!(decrypt_secret(&key, &enc).unwrap(), "super-secret-api-key");
        // Backwards compatible with existing plaintext
        assert_eq!(decrypt_secret(&key, "legacy-plaintext").unwrap(), "legacy-plaintext");
        assert_eq!(decrypt_secret(&key, "").unwrap(), "");

        let db = Database::open_in_memory().unwrap();

        // Vault password encrypted in DB, decrypted on read
        let v = db
            .create_vault(CreateVaultReq {
                bot_id: None,
                label: "Prod".into(),
                url: "https://prod.local".into(),
                username: "admin".into(),
                password: "my-vault-password".into(),
            })
            .unwrap();
        let raw_pw: String = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT password FROM vault_entries WHERE id = ?1",
                params![v.id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert!(raw_pw.starts_with("enc:v1:"));
        assert!(!raw_pw.contains("my-vault-password"));
        let listed = db.list_vault(None).unwrap();
        assert_eq!(listed[0].password, "my-vault-password");
    }

    #[test]
    fn test_sql_like_escaping_and_snippets() {
        assert_eq!(escape_like("100%_done\\ok"), "100\\%\\_done\\\\ok");

        let db = Database::open_in_memory().unwrap();
        let bot = db.list_bots().unwrap().remove(0);
        db.insert_message(&bot.id, "user", "CPU usage hit 100% on worker_1", None, vec![], None, false)
            .unwrap();
        db.insert_message(&bot.id, "user", "CPU usage hit 1000 on workerX1", None, vec![], None, false)
            .unwrap();

        let hits = db.search("100%").unwrap();
        assert_eq!(hits.messages.len(), 1);
        assert!(hits.messages[0].snippet.contains("100%"));

        let hits_u = db.search("worker_1").unwrap();
        assert_eq!(hits_u.messages.len(), 1);
        assert!(hits_u.messages[0].snippet.contains("worker_1"));
    }

    #[test]
    fn test_new_crud_methods_and_delete_bot_cleanup() {
        let db = Database::open_in_memory().unwrap();
        let bot = db
            .create_bot(CreateBotReq {
                name: "CRUD Bot".into(),
                shape: "circle".into(),
                color: "#1884fc".into(),
                description: String::new(),
                system_prompt: String::new(),
                role: None,
                provider: None,
                model: None,
                working_dir: None,
                antigravity_model: None,
            })
            .unwrap();

        // Messages: insert, edit, paginate, clear, rolling 7-day usage
        let m1 = db
            .insert_message(&bot.id, "user", "First", None, vec![], None, false)
            .unwrap();
        let m2 = db
            .insert_message(&bot.id, "assistant", "Second", None, vec![], None, true)
            .unwrap();
        let settings = db.get_settings().unwrap();
        assert!(settings.messages_sent >= 1);
        assert!(settings.weekly_usage_pct >= 1);

        let updated = db.update_message(&m1.id, "First edited").unwrap().unwrap();
        assert_eq!(updated.content, "First edited");
        let page = db.list_messages_paginated(&bot.id, Some(1), Some(1)).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, m2.id);

        let cleared = db.clear_bot_messages(&bot.id).unwrap();
        assert_eq!(cleared, 2);
        assert!(db.list_messages(&bot.id).unwrap().is_empty());

        // Vault update + connector credentials + bot member update/ownership
        let v = db
            .create_vault(CreateVaultReq {
                bot_id: Some(bot.id.clone()),
                label: "Old".into(),
                url: String::new(),
                username: "u1".into(),
                password: "p1".into(),
            })
            .unwrap();
        let v2 = db
            .update_vault(
                &v.id,
                PatchVaultReq {
                    label: Some("New".into()),
                    password: Some("p2".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(v2.label, "New");
        assert_eq!(v2.password, "p2");

        let conn_entry = db
            .add_bot_connector(
                &bot.id,
                AddBotConnectorReq {
                    app_id: "github".into(),
                    name: "GitHub".into(),
                    subtitle: String::new(),
                    category: "Developer tools".into(),
                    icon_key: "github".into(),
                },
            )
            .unwrap();
        assert!(!conn_entry.has_credentials);
        let conn_with_creds = db
            .update_connector_credentials(&conn_entry.id, Some("ghp_secret".into()), None)
            .unwrap()
            .unwrap();
        assert!(conn_with_creds.has_credentials);

        let mem = db
            .create_bot_member(
                &bot.id,
                CreateBotMemberReq {
                    name: "Bob".into(),
                    email: "bob@local".into(),
                    role: "member".into(),
                },
            )
            .unwrap();
        let promoted = db
            .update_bot_member(&bot.id, &mem.id, "manager")
            .unwrap()
            .unwrap();
        assert_eq!(promoted.role, "manager");
        // Wrong bot_id must NOT delete member
        assert!(!db.delete_bot_member_for_bot("bot-other", &mem.id).unwrap());

        // delete_bot cleans up bot connectors and vault_entries
        assert!(db.delete_bot(&bot.id).unwrap());
        assert!(db.list_connectors(Some(&bot.id)).unwrap().is_empty());
        assert!(db.list_vault(Some(&bot.id)).unwrap().is_empty());
    }

    #[test]
    fn test_delete_seeded_bot_and_no_reseed_on_reopen() {
        let tmp_dir = std::env::temp_dir().join(format!("clankers-reopen-{}", Uuid::new_v4()));
        {
            let db = Database::open(&tmp_dir).unwrap();
            let all_bots = db.list_bots_with_hidden(true).unwrap();
            assert_eq!(all_bots.len(), 4);

            // Pick a seeded bot that participates in threads and created them
            let target_id = "bot-tech-lead";
            db.add_bot_connector(
                target_id,
                AddBotConnectorReq {
                    app_id: "slack".into(),
                    name: "Slack".into(),
                    subtitle: String::new(),
                    category: "Communication".into(),
                    icon_key: "slack".into(),
                },
            )
            .unwrap();
            db.create_vault(CreateVaultReq {
                bot_id: Some(target_id.into()),
                label: "Chief Secret".into(),
                url: String::new(),
                username: "cos".into(),
                password: "pw".into(),
            })
            .unwrap();
            db.create_skill(
                target_id,
                CreateSkillReq {
                    name: "Triage".into(),
                    description: "Triage work".into(),
                    instructions: "Be fast".into(),
                },
            )
            .unwrap();

            assert!(db.delete_bot(target_id).unwrap());
            assert!(
                !db.list_bots_with_hidden(true)
                    .unwrap()
                    .iter()
                    .any(|b| b.id == target_id)
            );
            assert!(db.list_connectors(Some(target_id)).unwrap().is_empty());
            assert!(db.list_vault(Some(target_id)).unwrap().is_empty());
            assert!(db.list_skills(target_id).unwrap().is_empty());
            for t in db.list_threads().unwrap() {
                assert!(!t.participants.iter().any(|p| p.bot_id == target_id));
                assert_ne!(t.created_by_bot_id.as_deref(), Some(target_id));
            }

            // Delete all remaining bots
            for b in db.list_bots_with_hidden(true).unwrap() {
                assert!(db.delete_bot(&b.id).unwrap());
            }
            assert!(db.list_bots_with_hidden(true).unwrap().is_empty());
        }

        // Reopen on the same data_dir — deleted bots must NOT be resurrected
        {
            let db2 = Database::open(&tmp_dir).unwrap();
            assert!(db2.list_bots_with_hidden(true).unwrap().is_empty());
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_v3_persona_migration_upgrades_legacy_and_never_resurrects_deleted() {
        let tmp = std::env::temp_dir().join(format!("clankers-v3-mig-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let conn = Connection::open_in_memory().unwrap();
        let db = Database {
            conn: Arc::new(Mutex::new(conn)),
            bots_dir: tmp.join("bots"),
            attachments_dir: tmp.clone(),
            secret_key: [9u8; 32],
        };
        db.init_schema().unwrap();

        // Populate a legacy v2 DB where the user deleted `bot-research-scout`
        // and left Claude Code, Antigravity, QA Monitor, and Chief of Staff untouched.
        {
            let conn = db.conn.lock().unwrap();
            let ts = "2026-01-15T12:00:00Z";
            conn.execute_batch(
                "INSERT INTO settings (key, value_json) VALUES ('seeded_v1', '\"done\"');
                 INSERT INTO settings (key, value_json) VALUES ('migration_v2_chief_threads', '\"done\"');",
            )
            .unwrap();

            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model)
                 VALUES ('bot-chief-of-staff', 'Chief of Staff', 'star', '#f69412', 'Old desc', 'Old prompt', 1, 1, 0, 0, 'Preview', ?1, ?1, ?1, 'chief_of_staff', NULL, NULL)",
                params![ts],
            ).unwrap();
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model)
                 VALUES ('bot-claude-code', 'Claude Code', 'hexagon', '#f9670e', 'Old claude', 'Old claude prompt', 1, 0, 0, 0, 'Old preview', ?1, ?1, ?1, 'specialist', 'claude_code', NULL)",
                params![ts],
            ).unwrap();
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model)
                 VALUES ('bot-antigravity', 'Antigravity', 'flower', '#1884fc', 'Old agy', 'Old agy prompt', 1, 0, 0, 0, 'Old preview', ?1, ?1, ?1, 'specialist', 'antigravity', NULL)",
                params![ts],
            ).unwrap();
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model)
                 VALUES ('bot-qa-tester', 'QA Monitor', 'clover', '#a16b39', '', 'Old QA prompt', 1, 0, 0, 0, 'Old QA preview', ?1, ?1, ?1, 'specialist', NULL, NULL)",
                params![ts],
            ).unwrap();
            // Note: bot-research-scout intentionally omitted (simulates user deleting it)

            conn.execute(
                "INSERT INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
                 VALUES ('msg-cos-welcome', 'bot-chief-of-staff', 'assistant', 'Welcome! Spin up a thread with **@Claude Code**, **@Antigravity**, and the rest.', '[]', '[]', 'req_cos_001', ?1)",
                params![ts],
            ).unwrap();

            conn.execute(
                "INSERT INTO threads (id, title, slug, topic, status, created_by_bot_id, origin_message_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at)
                 VALUES ('thr-agent-architecture', 'Agent Architecture', 'agent-architecture', 'Coordinating Claude Code and Antigravity', 'active', 'bot-chief-of-staff', NULL, 0, 0, 'Aligned on @Claude Code and @Antigravity.', ?1, ?1, ?1)",
                params![ts],
            ).unwrap();
            conn.execute(
                "INSERT INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider, content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at)
                 VALUES ('tmsg-aa-1', 'thr-agent-architecture', 'bot', 'bot-chief-of-staff', 'Chief of Staff', 'star', '#f69412', NULL, 'Opened **#agent-architecture** for @Claude Code and @Antigravity.', NULL, '[]', '[]', '[]', NULL, 'req_aa_1', ?1)",
                params![ts],
            ).unwrap();
        }

        // Run migration twice to verify idempotency
        db.ensure_v3_persona_migration().unwrap();
        db.ensure_v3_persona_migration().unwrap();

        let bots = db.list_bots_with_hidden(true).unwrap();
        // Exactly 4 bots remain — deleted bot-research-scout is NOT resurrected and no duplicate bots created
        assert_eq!(bots.len(), 4);
        assert!(!bots.iter().any(|b| b.id == "bot-research-scout" || b.id == "bot-researcher"));

        let builder = db.get_bot("bot-claude-code").unwrap().unwrap();
        assert_eq!(builder.name, "Builder");
        assert!(builder.provider.is_none());
        assert!(builder.model.is_none());

        let tech_lead = db.get_bot("bot-antigravity").unwrap().unwrap();
        assert_eq!(tech_lead.name, "Tech Lead");
        assert!(tech_lead.provider.is_none());
        assert!(tech_lead.model.is_none());

        let qa = db.get_bot("bot-qa-tester").unwrap().unwrap();
        assert_eq!(qa.name, "QA Reviewer");
        assert!(qa.model.is_none());

        let cos_msgs = db.list_messages("bot-chief-of-staff").unwrap();
        assert!(cos_msgs[0].content.contains("@Tech Lead"));
        assert!(cos_msgs[0].content.contains("@Builder"));
        assert!(!cos_msgs[0].content.contains("@Claude Code"));

        let thr = db.get_thread("thr-agent-architecture").unwrap().unwrap();
        assert_eq!(thr.title, "Architecture Review");
        assert_eq!(thr.slug, "architecture-review");
        assert!(thr.last_message_preview.contains("@Builder"));
        assert!(thr.last_message_preview.contains("@Tech Lead"));

        let tmsgs = db.list_thread_messages("thr-agent-architecture").unwrap();
        assert!(tmsgs[0].content.contains("#architecture-review"));
        assert!(tmsgs[0].content.contains("@Builder"));
        assert!(tmsgs[0].content.contains("@Tech Lead"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_side_threads_lifecycle_and_counts() {
        let db = Database::open_in_memory().unwrap();

        // Create a parent thread with 2 participants
        let parent = db
            .create_thread(CreateThreadReq {
                title: "Checkout Redesign".into(),
                slug: None,
                topic: Some("Finalize checkout v2 architecture".into()),
                participant_ids: vec!["bot-tech-lead".into(), "bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: Some("bot-qa-reviewer".into()),
                origin_message_id: None,
                initial_message: Some("System kickoff".into()),
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert_eq!(parent.parent_thread_id, None);
        assert_eq!(parent.side_thread_count, 0);
        // System initial message is excluded from message_count
        assert_eq!(parent.message_count, 0);

        // Add a long markdown message to the parent thread
        let anchored = db
            .insert_thread_message(
                &parent.id,
                "bot",
                Some("bot-tech-lead".into()),
                "Tech Lead",
                Some("flower".into()),
                Some("#1884fc".into()),
                None,
                "## **Payment** `Retry` Strategy — Deep Dive Architecture Spec With Extra Details Beyond Fifty Four Chars\n\nSecond paragraph.",
                None,
                vec![],
                vec![],
                None,
                false,
            )
            .unwrap();

        let parent_after_msg = db.get_thread(&parent.id).unwrap().unwrap();
        assert_eq!(parent_after_msg.message_count, 1);

        // 1. Create a message-anchored side thread (with empty title & participant_ids to test derivation & inheritance)
        let (side1, created1) = db
            .create_or_get_side_thread(
                &parent.id,
                CreateSideThreadReq {
                    title: None,
                    topic: None,
                    parent_message_id: Some(anchored.id.clone()),
                    participant_ids: vec![],
                    initial_message: None,
                },
            )
            .unwrap();
        assert!(created1);
        assert_eq!(side1.parent_thread_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(side1.parent_message_id.as_deref(), Some(anchored.id.as_str()));
        assert_eq!(side1.topic, "Finalize checkout v2 architecture");
        assert!(side1.title.chars().count() <= 54);
        assert!(side1.title.starts_with("Payment Retry Strategy"));
        assert!(!side1.title.contains('#'));
        assert!(!side1.title.contains('*'));
        assert!(!side1.title.contains('`'));
        // Inherited all 3 participants from parent (chief + tech-lead + builder)
        assert_eq!(side1.participants.len(), 3);

        // 2. Idempotent open-or-create for the same anchored message
        let (side1_again, created_again) = db
            .create_or_get_side_thread(
                &parent.id,
                CreateSideThreadReq {
                    title: Some("Ignored Title".into()),
                    topic: None,
                    parent_message_id: Some(anchored.id.clone()),
                    participant_ids: vec![],
                    initial_message: None,
                },
            )
            .unwrap();
        assert!(!created_again);
        assert_eq!(side1_again.id, side1.id);

        // 3. 1-level nesting enforcement: creating a side thread on a side thread attaches to root parent
        let (side2, created2) = db
            .create_or_get_side_thread(
                &side1.id,
                CreateSideThreadReq {
                    title: Some("Webhook Idempotency".into()),
                    topic: Some("Dedupe Stripe events".into()),
                    parent_message_id: None,
                    participant_ids: vec!["bot-qa-reviewer".into()],
                    initial_message: Some("Side thread opened".into()),
                },
            )
            .unwrap();
        assert!(created2);
        assert_eq!(side2.parent_thread_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(side2.parent_message_id, None);
        assert_eq!(side2.title, "Webhook Idempotency");
        assert_eq!(side2.topic, "Dedupe Stripe events");
        assert_eq!(side2.participants.len(), 1);
        assert_eq!(side2.participants[0].bot_id, "bot-qa-reviewer");

        // 4. Default list_threads excludes side threads; filtered(true) includes them
        let top_level = db.list_threads().unwrap();
        assert!(!top_level.iter().any(|t| t.id == side1.id || t.id == side2.id));
        let parent_listed = top_level.iter().find(|t| t.id == parent.id).unwrap();
        assert_eq!(parent_listed.side_thread_count, 2);
        assert_eq!(parent_listed.message_count, 1);

        let all_threads = db.list_threads_filtered(true).unwrap();
        assert!(all_threads.iter().any(|t| t.id == side1.id));
        assert!(all_threads.iter().any(|t| t.id == side2.id));

        let side_list = db.list_side_threads(&parent.id).unwrap();
        assert_eq!(side_list.len(), 2);

        // 5. Add 1 system + 2 non-system replies in side1 and verify parent message metadata
        db.insert_thread_message(
            &side1.id,
            "system",
            None,
            "System",
            None,
            None,
            None,
            "System note",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();
        db.insert_thread_message(
            &side1.id,
            "user",
            None,
            "User",
            None,
            None,
            None,
            "Should we use exponential backoff?",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();
        db.insert_thread_message(
            &side1.id,
            "bot",
            Some("bot-tech-lead".into()),
            "Tech Lead",
            Some("flower".into()),
            Some("#1884fc".into()),
            None,
            "Yes, capped at 30s with jitter.",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();

        let parent_msgs = db.list_thread_messages_paginated(&parent.id, None, None).unwrap();
        let anchored_loaded = parent_msgs.iter().find(|m| m.id == anchored.id).unwrap();
        assert_eq!(anchored_loaded.side_thread_id.as_deref(), Some(side1.id.as_str()));
        assert_eq!(anchored_loaded.side_thread_reply_count, 2);

        let side1_reloaded = db.get_thread(&side1.id).unwrap().unwrap();
        assert_eq!(side1_reloaded.message_count, 2);

        // 6. Reject anchoring to a message that does not belong to parent
        let bad_anchor = db.create_or_get_side_thread(
            &parent.id,
            CreateSideThreadReq {
                title: None,
                topic: None,
                parent_message_id: Some("tmsg-does-not-exist".into()),
                participant_ids: vec![],
                initial_message: None,
            },
        );
        assert!(bad_anchor.is_err());

        // 7. Cascade delete parent thread removes child side threads and their messages
        assert!(db.delete_thread(&parent.id).unwrap());
        assert!(db.get_thread(&parent.id).unwrap().is_none());
        assert!(db.get_thread(&side1.id).unwrap().is_none());
        assert!(db.get_thread(&side2.id).unwrap().is_none());
        assert!(db.list_thread_messages(&side1.id).unwrap().is_empty());
    }

    #[test]
    fn test_teams_seed_crud_thread_expansion_and_cascade() {
        let db = Database::open_in_memory().unwrap();

        // 1. Fresh DBs do NOT seed default multi-bot teams
        assert!(db.list_teams().unwrap().is_empty());
        db.ensure_v4_teams_seed().unwrap();
        assert!(db.list_teams().unwrap().is_empty());

        // Creating a thread with no explicit participants leaves participants empty
        // (chats run directly via the neutral plain-LLM harness, decoupled from job-runner bots).
        let default_thr = db
            .create_thread(CreateThreadReq {
                title: "Direct LLM Chat".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert!(default_thr.participants.is_empty());

        // 2. Team CRUD + validation (backwards-compatible DB schema)
        assert!(db
            .create_team(CreateTeamReq {
                name: "   ".into(),
                description: "Invalid".into(),
                color: "#1884fc".into(),
                bot_ids: vec![],
                project_ids: vec![],
                workspace_path: None,
                auto_create_workspace: false,
            })
            .is_err());

        // Reject unknown bot_ids instead of silently dropping them
        assert!(db
            .create_team(CreateTeamReq {
                name: "Bad Bot Team".into(),
                description: "Contains nonexistent bot".into(),
                color: "#13b8a3".into(),
                bot_ids: vec!["bot-builder".into(), "bot-nonexistent".into()],
                project_ids: vec![],
                workspace_path: None,
                auto_create_workspace: false,
            })
            .is_err());

        let created = db
            .create_team(CreateTeamReq {
                name: "Platform Team".into(),
                description: "Infra and reliability".into(),
                color: "#13b8a3".into(),
                bot_ids: vec![
                    "bot-builder".into(),
                    "bot-tech-lead".into(),
                    "bot-builder".into(),
                ],
                project_ids: vec![],
                workspace_path: None,
                auto_create_workspace: false,
            })
            .unwrap();
        assert_eq!(created.name, "Platform Team");
        assert_eq!(created.description, "Infra and reliability");
        assert_eq!(created.color, "#13b8a3");
        // Duplicate deduped cleanly
        assert_eq!(created.members.len(), 2);
        let created_ids: Vec<&str> = created.members.iter().map(|m| m.bot_id.as_str()).collect();
        assert!(created_ids.contains(&"bot-builder"));
        assert!(created_ids.contains(&"bot-tech-lead"));

        // Reject empty name on update
        assert!(db
            .update_team(
                &created.id,
                UpdateTeamReq {
                    name: Some("  ".into()),
                    ..Default::default()
                },
            )
            .is_err());

        // Update fields and replace members
        let updated = db
            .update_team(
                &created.id,
                UpdateTeamReq {
                    name: Some("Core Platform".into()),
                    description: Some("Core infra".into()),
                    color: Some("#fc2c3e".into()),
                    bot_ids: Some(vec![
                        "bot-tech-lead".into(),
                        "bot-missing".into(),
                        "bot-qa-reviewer".into(),
                    ]),
                    project_ids: None,
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.name, "Core Platform");
        assert_eq!(updated.description, "Core infra");
        assert_eq!(updated.color, "#fc2c3e");
        assert_eq!(updated.members.len(), 2);
        assert_eq!(updated.members[0].bot_id, "bot-tech-lead");
        assert_eq!(updated.members[1].bot_id, "bot-qa-reviewer");

        // 3. Deleting a bot cascades removal from team_members
        assert!(db.delete_bot("bot-qa-reviewer").unwrap());
        let platform_after = db.get_team(&created.id).unwrap().unwrap();
        assert_eq!(platform_after.members.len(), 1);
        assert_eq!(platform_after.members[0].bot_id, "bot-tech-lead");

        // 4. Delete team
        assert!(db.delete_team(&created.id).unwrap());
        assert!(!db.delete_team(&created.id).unwrap());
        assert!(db.get_team(&created.id).unwrap().is_none());
    }

    #[test]
    fn test_thread_decisions_lifecycle_and_handoff_metadata() {
        let db = Database::open_in_memory().unwrap();

        let main = db
            .create_thread(CreateThreadReq {
                title: "Auth Migration".into(),
                slug: None,
                topic: Some("Move to short-lived JWTs".into()),
                participant_ids: vec!["bot-tech-lead".into(), "bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        // Post a bot message containing open decisions
        let bot_msg = db
            .insert_thread_message(
                &main.id,
                "bot",
                Some("bot-tech-lead".into()),
                "Tech Lead",
                None,
                None,
                None,
                "Spec ready.\n\n### Open Decisions\n- **Token TTL**: 15m vs 60m\n- **Refresh Store**: Redis vs Postgres",
                None,
                vec![],
                vec![],
                None,
                true,
            )
            .unwrap();

        // Opening a side thread on bot_msg auto-extracts decisions and links side_thread_id
        let (side, created) = db
            .create_or_get_side_thread(
                &main.id,
                CreateSideThreadReq {
                    parent_message_id: Some(bot_msg.id.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(created);
        assert_eq!(side.decision_count, 2);
        assert_eq!(side.open_decision_count, 2);

        // Re-running ensure_decisions_for_message is idempotent
        let ensured_again = db
            .ensure_decisions_for_message(&main.id, &bot_msg.id, &bot_msg.content, Some(&side.id))
            .unwrap();
        assert_eq!(ensured_again.len(), 2);

        let all_decs = db.list_thread_decisions(&main.id, None).unwrap();
        assert_eq!(all_decs.len(), 2);

        // Thread and ThreadMessage decision counts are hydrated
        let main_reloaded = db.get_thread(&main.id).unwrap().unwrap();
        assert_eq!(main_reloaded.decision_count, 2);
        assert_eq!(main_reloaded.open_decision_count, 2);
        assert_eq!(main_reloaded.side_thread_count, 1);

        let msgs = db.list_thread_messages(&main.id).unwrap();
        let hydrated_msg = msgs.iter().find(|m| m.id == bot_msg.id).unwrap();
        assert_eq!(hydrated_msg.decision_count, 2);
        assert_eq!(hydrated_msg.open_decision_count, 2);

        // Open decision sub-chat idempotently; must NOT appear in list_threads or list_side_threads
        let dec0_id = all_decs[0].id.clone();
        let (dec_after_open, sub1, sub1_msgs) = db
            .open_decision_sub_chat(&dec0_id)
            .unwrap()
            .expect("sub-chat should open");
        assert_eq!(dec_after_open.sub_thread_id.as_deref(), Some(sub1.id.as_str()));
        assert_eq!(sub1.decision_id.as_deref(), Some(dec0_id.as_str()));
        assert_eq!(sub1.participants.len(), 2);
        assert_eq!(sub1_msgs.len(), 0); // no redundant system opener message

        // Calling open_decision_sub_chat again returns the same sub-thread
        let (_, sub1_again, _) = db.open_decision_sub_chat(&dec0_id).unwrap().unwrap();
        assert_eq!(sub1_again.id, sub1.id);

        // Decision sub-chat must not pollute main thread list or side thread list/count
        let top_threads = db.list_threads_filtered(false).unwrap();
        assert!(!top_threads.iter().any(|t| t.id == sub1.id));
        let side_threads = db.list_side_threads(&main.id).unwrap();
        assert_eq!(side_threads.len(), 1);
        assert!(!side_threads.iter().any(|t| t.id == sub1.id));
        let main_after_sub = db.get_thread(&main.id).unwrap().unwrap();
        assert_eq!(main_after_sub.side_thread_count, 1);

        // Post a non-system message in sub-chat and verify decision.message_count increments
        db.insert_thread_message(
            &sub1.id,
            "user",
            None,
            "Local User",
            None,
            None,
            None,
            "Let's go with 15m TTL.",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();
        let dec0_with_count = db.get_decision(&dec0_id).unwrap().unwrap();
        assert_eq!(dec0_with_count.message_count, 1);

        // Resolve dec0 -> open-first sorting must place the remaining open decision FIRST
        let resolved = db
            .update_decision(
                &dec0_id,
                UpdateDecisionReq {
                    status: Some("resolved".into()),
                    resolution: Some("Use 15m TTL with silent refresh".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(resolved.status, "resolved");
        assert!(resolved.resolved_at.is_some());

        let sorted = db.list_thread_decisions(&main.id, None).unwrap();
        assert_eq!(sorted.len(), 2);
        assert_eq!(sorted[0].status, "open");
        assert_eq!(sorted[1].id, dec0_id);
        assert_eq!(sorted[1].status, "resolved");

        // Reopening sub-chat after resolution still returns the same sub-thread
        let (_, sub1_reopened, reopened_msgs) = db.open_decision_sub_chat(&dec0_id).unwrap().unwrap();
        assert_eq!(sub1_reopened.id, sub1.id);
        assert_eq!(reopened_msgs.len(), 1);

        // Handoff pickup metadata update
        let pickup = db
            .insert_thread_message(
                &main.id,
                "bot",
                Some("bot-builder".into()),
                "Builder",
                None,
                None,
                None,
                "Picking this up from @Tech Lead — implement JWT TTL",
                Some(bot_msg.id.clone()),
                vec![],
                vec![],
                Some(serde_json::json!({
                    "kind": "handoff_pickup",
                    "status": "in_progress",
                })),
                false,
            )
            .unwrap();
        let updated_pickup = db
            .update_thread_message_metadata(
                &pickup.id,
                serde_json::json!({
                    "kind": "handoff_pickup",
                    "status": "completed",
                    "response_message_id": "tmsg-resp-1",
                }),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            updated_pickup
                .metadata
                .as_ref()
                .and_then(|m| m.get("status"))
                .and_then(|v| v.as_str()),
            Some("completed")
        );

        // Deleting a decision also deletes its sub-thread
        assert!(db.delete_decision(&dec0_id).unwrap());
        assert!(db.get_decision(&dec0_id).unwrap().is_none());
        assert!(db.get_thread(&sub1.id).unwrap().is_none());

        // Deleting main thread cascades remaining decisions
        assert!(db.delete_thread(&main.id).unwrap());
        assert!(db.list_thread_decisions(&main.id, None).unwrap().is_empty());
    }

    #[test]
    fn test_thread_execution_mode_and_working_dir_normalization() {
        let db = Database::open_in_memory().unwrap();

        let acp_thread = db
            .create_thread(CreateThreadReq {
                title: "Team Sprint".into(),
                slug: None,
                topic: Some("Coordinate team".into()),
                participant_ids: vec!["bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: Some("acp_swarm".into()),
                acp_working_dir: Some("/tmp/my-repo".into()),
            })
            .unwrap();
        assert_eq!(acp_thread.execution_mode, "orchestrated");
        assert_eq!(acp_thread.acp_working_dir.as_deref(), Some("/tmp/my-repo"));

        // Legacy or unknown execution_mode inputs always normalize to "orchestrated"
        let normalized = db
            .create_thread(CreateThreadReq {
                title: "Normal Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: Some("unknown_mode".into()),
                acp_working_dir: Some("   ".into()),
            })
            .unwrap();
        assert_eq!(normalized.execution_mode, "orchestrated");
        assert_eq!(normalized.acp_working_dir, None);

        // Thread-level decision deduplication
        let extracted = vec![
            orchestrator::ExtractedDecision {
                title: "Auth Mode".into(),
                summary: "JWT vs Cookies".into(),
                ..Default::default()
            },
            orchestrator::ExtractedDecision {
                title: "Token TTL".into(),
                summary: "15m vs 1h".into(),
                ..Default::default()
            },
        ];
        let (all1, created1) = db
            .ensure_decisions_from_extracted(&acp_thread.id, None, &extracted, None)
            .unwrap();
        assert_eq!(all1.len(), 2);
        assert_eq!(created1.len(), 2);

        // Re-inserting with different casing should return 0 newly_created
        let dup = vec![orchestrator::ExtractedDecision {
            title: "auth mode".into(),
            summary: "Duplicate".into(),
            ..Default::default()
        }];
        let (all2, created2) = db
            .ensure_decisions_from_extracted(&acp_thread.id, None, &dup, None)
            .unwrap();
        assert_eq!(all2.len(), 1);
        assert!(created2.is_empty());

        // Empty title should fall back to goal/topic
        let untitled = db
            .create_thread(CreateThreadReq {
                title: "   ".into(),
                slug: None,
                topic: Some("Build a website about apples\nWith orchard photos".into()),
                participant_ids: vec!["bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert_eq!(untitled.title, "Build a website about apples");
        assert_eq!(untitled.slug, "build-a-website-about-apples");
    }

    #[test]
    fn test_projects_crud_team_auto_workspace_and_thread_inheritance() {
        let tmp_base =
            std::env::temp_dir().join(format!("clankers-projects-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_base).unwrap();
        std::env::set_var("CLANKERS_WORKSPACES_DIR", &tmp_base);

        let db = Database::open_in_memory().unwrap();

        // 1. Create a project with no explicit path -> auto-creates folder under CLANKERS_WORKSPACES_DIR
        let p1 = db
            .create_project(CreateProjectReq {
                name: "Apples Site".into(),
                description: "Static site about apples".into(),
                path: None,
                color: "#22c55e".into(),
            })
            .unwrap();
        assert_eq!(p1.name, "Apples Site");
        assert!(std::path::Path::new(&p1.path).is_dir());
        assert!(p1.path.ends_with("apples-site"));

        // 2. Create a team with auto_create_workspace = true -> auto-creates a project & attaches it
        let team = db
            .create_team(CreateTeamReq {
                name: "Web Studio".into(),
                description: "Builds web apps".into(),
                color: "#1884fc".into(),
                bot_ids: vec!["bot-builder".into()],
                project_ids: vec![],
                workspace_path: None,
                auto_create_workspace: true,
            })
            .unwrap();
        assert_eq!(team.projects.len(), 1);
        assert_eq!(team.projects[0].name, "Web Studio");
        assert!(std::path::Path::new(&team.projects[0].path).is_dir());

        // 3. Create thread with team_ids + explicit project_ids -> inherits & dedupes (explicit first)
        let thr = db
            .create_thread(CreateThreadReq {
                title: "Launch Apples".into(),
                slug: None,
                topic: Some("Ship apples site".into()),
                participant_ids: vec![],
                team_ids: vec![team.id.clone()],
                project_ids: vec![p1.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert_eq!(thr.projects.len(), 2);
        assert_eq!(thr.projects[0].id, p1.id);
        assert_eq!(thr.projects[1].id, team.projects[0].id);

        // 4. Remove & re-add project on thread
        let after_rm = db.remove_thread_project(&thr.id, &p1.id).unwrap().unwrap();
        assert_eq!(after_rm.projects.len(), 1);
        let (_, after_add) = db.add_thread_project(&thr.id, &p1.id).unwrap().unwrap();
        assert_eq!(after_add.projects.len(), 2);

        // 5. Delete project removes DB record & joins without deleting disk folder
        assert!(db.delete_project(&p1.id).unwrap());
        assert!(std::path::Path::new(&p1.path).is_dir());
        let thr_after_del = db.get_thread(&thr.id).unwrap().unwrap();
        assert_eq!(thr_after_del.projects.len(), 1);

        std::env::remove_var("CLANKERS_WORKSPACES_DIR");
        let _ = fs::remove_dir_all(&tmp_base);
    }

    #[test]
    fn test_project_path_validation_and_workspaces_base_precedence() {
        let db = Database::open_in_memory().unwrap();

        // Explicit relative path is rejected
        assert!(db
            .create_project(CreateProjectReq {
                name: "Rel".into(),
                description: String::new(),
                path: Some("relative/path".into()),
                color: "#1884fc".into(),
            })
            .is_err());

        // Explicit nonexistent absolute path is rejected
        let missing = std::env::temp_dir().join(format!("clankers-missing-{}", Uuid::new_v4()));
        assert!(db
            .create_project(CreateProjectReq {
                name: "Missing".into(),
                description: String::new(),
                path: Some(missing.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .is_err());

        // Precedence: CLANKERS_WORKSPACES_DIR > CLANKERS_DATA_DIR/workspaces > ~/Clankers/workspaces
        assert_eq!(
            Database::resolve_workspaces_base_dir(Some("/custom/ws"), Some("/custom/data")),
            std::path::PathBuf::from("/custom/ws")
        );
        assert_eq!(
            Database::resolve_workspaces_base_dir(None, Some("/tmp/clankers-isolated")),
            std::path::PathBuf::from("/tmp/clankers-isolated/workspaces")
        );
        assert_eq!(
            Database::resolve_workspaces_base_dir(Some("   "), Some("/tmp/clankers-isolated")),
            std::path::PathBuf::from("/tmp/clankers-isolated/workspaces")
        );
    }

    #[test]
    fn test_artifacts_crud_hydration_and_cleanup() {
        let db = Database::open_in_memory().unwrap();
        let bot = db
            .create_bot(CreateBotReq {
                name: "Spec Bot".into(),
                shape: "hexagon".into(),
                color: "#1884fc".into(),
                description: String::new(),
                system_prompt: String::new(),
                role: None,
                provider: None,
                model: None,
                working_dir: None,
                antigravity_model: None,
            })
            .unwrap();

        let msg = db
            .insert_message(&bot.id, "assistant", "Here is the spec.", None, vec![], None, true)
            .unwrap();

        let art = db
            .create_artifact(CreateArtifactReq {
                scope_type: "bot".into(),
                scope_id: Some(bot.id.clone()),
                message_id: None,
                created_by_bot_id: Some(bot.id.clone()),
                title: "API Spec".into(),
                kind: "markdown".into(),
                source_type: "inline".into(),
                url: None,
                file_path: None,
                content: Some("# API Spec\n\nDetails.".into()),
                language: Some("markdown".into()),
                pinned: false,
            })
            .unwrap();
        assert!(!art.preview_token.is_empty());
        assert_eq!(art.preview_url, None);

        // Preview token lookup
        let by_tok = db
            .get_artifact_by_preview_token(&art.preview_token)
            .unwrap()
            .unwrap();
        assert_eq!(by_tok.id, art.id);

        // Attach to message & verify list_messages hydration
        let attached = db
            .attach_artifacts_to_message(&[art.id.clone()], &msg.id)
            .unwrap();
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0].message_id.as_deref(), Some(msg.id.as_str()));

        let msgs = db.list_messages(&bot.id).unwrap();
        let hydrated = msgs.iter().find(|m| m.id == msg.id).unwrap();
        assert_eq!(hydrated.artifacts.len(), 1);
        assert_eq!(hydrated.artifacts[0].title, "API Spec");

        // Scoped listing
        let list = db.list_artifacts(Some("bot"), Some(&bot.id)).unwrap();
        assert_eq!(list.len(), 1);

        // Delete bot cleans up scoped artifacts
        assert!(db.delete_bot(&bot.id).unwrap());
        let list_after = db.list_artifacts(Some("bot"), Some(&bot.id)).unwrap();
        assert!(list_after.is_empty());
    }

    #[test]
    fn test_antigravity_settings_bot_models_and_legacy_json_compat() {
        let db = Database::open_in_memory().unwrap();

        // Default settings start on Antigravity ACP with default model
        let s0 = db.get_settings().unwrap();
        assert_eq!(s0.antigravity_cli_path, "agy");
        assert_eq!(s0.antigravity_model, "neon");
        assert_eq!(s0.antigravity_agent, "");
        assert!(!s0.antigravity_minimal_customizations);
        assert_eq!(s0.antigravity_permission_mode, "default");

        // Updating Antigravity settings normalizes permission mode
        let s1 = db
            .patch_settings(PatchSettingsReq {
                antigravity_cli_path: Some("/usr/local/bin/agy".into()),
                antigravity_model: Some("gemini-4-neon-high".into()),
                antigravity_agent: Some("  lean-coder  ".into()),
                antigravity_minimal_customizations: Some(true),
                antigravity_working_dir: Some("/tmp/agy-ws".into()),
                antigravity_permission_mode: Some("acceptEdits".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(s1.antigravity_cli_path, "/usr/local/bin/agy");
        assert_eq!(s1.antigravity_model, "gemini-4-neon-high");
        assert_eq!(s1.antigravity_agent, "lean-coder");
        assert!(s1.antigravity_minimal_customizations);
        assert_eq!(s1.antigravity_working_dir, "/tmp/agy-ws");
        assert_eq!(s1.antigravity_permission_mode, "accept-edits");

        // Both top-level threads and side threads default to orchestrated
        let t_agy = db
            .create_thread(CreateThreadReq {
                title: "Global Agy Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert_eq!(t_agy.execution_mode, "orchestrated");

        let t_agy_side = db
            .create_thread(CreateThreadReq {
                title: "Side Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: Some(t_agy.id.clone()),
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert_eq!(t_agy_side.execution_mode, "orchestrated");

        // Legacy settings JSON containing removed Pi/Claude fields still deserializes cleanly
        {
            let conn = db.conn.lock().unwrap();
            let legacy_json = serde_json::json!({
                "user_name": "Legacy User",
                "user_email": "legacy@clankers.local",
                "user_initials": "LU",
                "theme": "Dark",
                "accent": "Bot color",
                "language": "Follow system",
                "spellcheck": true,
                "send_with_cmd_enter": false,
                "microphone": "System default",
                "hardware_acceleration": true,
                "execution_mode": "Ask every time",
                "route_traffic": true,
                "read_texts": false,
                "send_texts": false,
                "weekly_usage_pct": 0,
                "messages_sent": 0,
                "agent_engine": "pi",
                "pi_cli_path": "/opt/homebrew/bin/pi",
                "pi_model": "openai-codex/gpt-5.4",
                "claude_cli_path": "/opt/homebrew/bin/claude",
                "antigravity_model": "pro"
            })
            .to_string();
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('app', ?1)",
                params![legacy_json],
            )
            .unwrap();
        }
        let reloaded = db.get_settings().unwrap();
        assert_eq!(reloaded.user_name, "Legacy User");
        assert_eq!(reloaded.antigravity_model, "pro");

        // Bots persist and clear antigravity_model overrides
        let bot = db
            .create_bot(CreateBotReq {
                name: "ACP Bot".into(),
                shape: "hexagon".into(),
                color: "#1884fc".into(),
                description: String::new(),
                system_prompt: String::new(),
                role: None,
                provider: None,
                model: None,
                working_dir: None,
                antigravity_model: Some("gemini-4-neon-high".into()),
            })
            .unwrap();
        assert_eq!(bot.antigravity_model.as_deref(), Some("gemini-4-neon-high"));

        let updated = db
            .update_bot(
                &bot.id,
                UpdateBotReq {
                    antigravity_model: Some(Some("pro".into())),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.antigravity_model.as_deref(), Some("pro"));

        let cleared = db
            .update_bot(
                &bot.id,
                UpdateBotReq {
                    antigravity_model: Some(None),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(cleared.antigravity_model, None);
    }

    #[test]
    fn test_v5_plan_execute_migration_upgrades_defaults_and_preserves_custom_prompts() {
        // 1. Fresh DB seeds Tech Lead and Builder with neon via v6 migration
        let fresh = Database::open_in_memory().unwrap();
        let tl = fresh.get_bot("bot-tech-lead").unwrap().unwrap();
        let builder = fresh.get_bot("bot-builder").unwrap().unwrap();
        assert_eq!(tl.antigravity_model.as_deref(), Some("neon"));
        assert!(tl.system_prompt.contains("Planning & Review lead"));
        assert_eq!(builder.antigravity_model.as_deref(), Some("neon"));
        assert!(builder.system_prompt.contains("Execution engineer"));

        // 2. Existing DB with legacy default prompts upgrades cleanly, while preserving custom prompts/models
        let db = Database::open_in_memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute("DELETE FROM settings WHERE key = 'migration_v5_plan_execute'", []).unwrap();
            conn.execute(
                "UPDATE bots
                 SET antigravity_model = NULL,
                     description = 'Old desc',
                     system_prompt = 'You are Tech Lead, a principal systems architect specializing in architecture, system design, engineering trade-offs, and high-signal technical reviews.'
                 WHERE id = 'bot-tech-lead'",
                [],
            ).unwrap();
            conn.execute(
                "UPDATE bots
                 SET antigravity_model = 'gemini-4-neon-high',
                     description = 'Custom builder',
                     system_prompt = 'My custom builder prompt'
                 WHERE id = 'bot-builder'",
                [],
            ).unwrap();
        }

        // Run migration twice for idempotency
        db.ensure_v5_plan_execute_personas().unwrap();
        db.ensure_v5_plan_execute_personas().unwrap();

        let tl_after = db.get_bot("bot-tech-lead").unwrap().unwrap();
        assert_eq!(tl_after.antigravity_model.as_deref(), Some("pro"));
        assert!(tl_after.system_prompt.contains("Planning & Review lead"));

        let builder_after = db.get_bot("bot-builder").unwrap().unwrap();
        assert_eq!(builder_after.antigravity_model.as_deref(), Some("gemini-4-neon-high"));
        assert_eq!(builder_after.system_prompt, "My custom builder prompt");
    }

    #[test]
    fn test_agent_runs_crud_and_checkpointing() {
        let db = Database::open_in_memory().unwrap();
        let thr = db
            .create_thread(CreateThreadReq {
                title: "Durable Thread".into(),
                slug: Some("durable-thread".into()),
                topic: None,
                participant_ids: vec!["bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let created = db
            .create_agent_run("thread", &thr.id, Some("msg-1"), "{\"kind\":\"thread\"}")
            .unwrap();
        assert_eq!(created.status, "running");
        assert_eq!(created.attempt_count, 0);

        let running = db.list_running_agent_runs().unwrap();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].id, created.id);

        db.update_agent_run_checkpoint(
            &created.id,
            "{\"kind\":\"thread\",\"step\":2}",
            Some("bot-builder"),
            Some("Builder"),
            Some("Applying fix"),
            "partial delta...",
        )
        .unwrap();
        db.update_agent_run_partial_output(&created.id, "partial delta... more text")
            .unwrap();
        let attempt = db.increment_agent_run_attempt(&created.id).unwrap();
        assert_eq!(attempt, 1);

        let fetched = db.get_agent_run(&created.id).unwrap().unwrap();
        assert_eq!(fetched.state_json, "{\"kind\":\"thread\",\"step\":2}");
        assert_eq!(fetched.active_bot_id.as_deref(), Some("bot-builder"));
        assert_eq!(fetched.active_activity.as_deref(), Some("Applying fix"));
        assert_eq!(fetched.partial_output, "partial delta... more text");
        assert_eq!(fetched.attempt_count, 1);

        db.finish_agent_run(&created.id, "completed", None).unwrap();
        assert!(db.list_running_agent_runs().unwrap().is_empty());
        let finished = db.get_agent_run(&created.id).unwrap().unwrap();
        assert_eq!(finished.status, "completed");
        assert!(finished.completed_at.is_some());
        assert_eq!(finished.active_bot_id, None);

        // Cancel running runs by scope & cleanup
        let r2 = db
            .create_agent_run("bot", "bot-builder", None, "{\"kind\":\"bot\"}")
            .unwrap();
        assert_eq!(db.cancel_running_runs_for_scope("bot", "bot-builder").unwrap(), 1);
        assert_eq!(
            db.get_agent_run(&r2.id).unwrap().unwrap().status,
            "cancelled"
        );
        assert_eq!(db.delete_agent_runs_for_scope("bot", "bot-builder").unwrap(), 1);
        assert!(db.get_agent_run(&r2.id).unwrap().is_none());
        db.wal_checkpoint_passive().unwrap();
    }

    #[test]
    fn test_list_global_action_cards_and_agent_tasks() {
        let db = Database::open_in_memory().unwrap();
        let thr = db
            .create_thread(CreateThreadReq {
                title: "Global Feed Check".into(),
                slug: Some("global-feed-check".into()),
                topic: None,
                participant_ids: vec!["bot-tech-lead".into(), "bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let status_msg = db
            .insert_thread_message(
                &thr.id,
                "bot",
                Some("bot-tech-lead".into()),
                "Tech Lead",
                Some("hexagon".into()),
                Some("#1884fc".into()),
                None,
                "Outlined plan and handed off.",
                None,
                vec![],
                vec![],
                Some(serde_json::json!({
                    "kind": "status_update",
                    "status": "completed",
                    "summary": "Outlined plan and handed off."
                })),
                false,
            )
            .unwrap();

        let _pickup = db
            .insert_thread_message(
                &thr.id,
                "bot",
                Some("bot-builder".into()),
                "Builder",
                Some("square".into()),
                Some("#f97316".into()),
                None,
                "Picking up implementation",
                Some(status_msg.id.clone()),
                vec![],
                vec![],
                Some(serde_json::json!({
                    "kind": "handoff_pickup",
                    "status": "in_progress",
                    "task_summary": "Implement sanitizer module"
                })),
                false,
            )
            .unwrap();

        let dec = db
            .create_decision(
                &thr.id,
                CreateDecisionReq {
                    title: "Include legacy cleanup?".into(),
                    summary: "Decide whether to clean old rows now.".into(),
                    source_message_id: Some(status_msg.id.clone()),
                    ..Default::default()
                },
            )
            .unwrap();

        let _dec_msg = db
            .insert_thread_message(
                &thr.id,
                "bot",
                Some("bot-tech-lead".into()),
                "Tech Lead",
                None,
                None,
                None,
                &dec.title,
                Some(status_msg.id.clone()),
                vec![],
                vec![],
                Some(serde_json::json!({
                    "kind": "decision_needed",
                    "decision_id": dec.id,
                    "decision_title": dec.title,
                    "summary": dec.summary,
                    "status": "open"
                })),
                false,
            )
            .unwrap();

        let _blocked_msg = db
            .insert_thread_message(
                &thr.id,
                "bot",
                Some("bot-tech-lead".into()),
                "Tech Lead",
                Some("hexagon".into()),
                Some("#1884fc".into()),
                None,
                "_[Thinking...]_\nBlocked waiting on staging API token.",
                None,
                vec![],
                vec![],
                Some(serde_json::json!({
                    "kind": "status_update",
                    "status": "blocked",
                    "summary": "_[Thinking...]_ Blocked waiting on staging API token."
                })),
                false,
            )
            .unwrap();

        let cards = db.list_global_action_cards(40).unwrap();
        assert!(cards.iter().any(|c| c.kind == "decision" && !c.resolved && c.thread_id == thr.id));
        // Routine completed status_update is filtered out of actionable cards
        assert!(!cards.iter().any(|c| c.kind == "status" && c.message_id.as_deref() == Some(status_msg.id.as_str())));
        // Blocked status_update IS included and has ACP markers stripped
        let blocked_card = cards
            .iter()
            .find(|c| c.kind == "status" && c.status == "blocked" && c.thread_id == thr.id)
            .expect("blocked status card should be present");
        assert!(!blocked_card.content.contains("Thinking"));
        assert!(blocked_card.content.contains("Blocked waiting on staging API token."));

        let tasks = db.list_global_agent_tasks(40).unwrap();
        assert!(tasks.iter().any(|t| t.bot_id == "bot-builder" && t.status == "in_progress"));
        assert!(tasks.iter().any(|t| t.bot_id == "bot-tech-lead" && t.status == "needs_input"));
    }

    #[test]
    fn test_thread_workflow_persistence() {
        let db = Database::open_in_memory().unwrap();
        let thr = db
            .create_thread(CreateThreadReq {
                title: "Workflow Feature".into(),
                slug: None,
                topic: Some("Verify durable workflow metadata".into()),
                participant_ids: vec!["bot-tech-lead".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert!(thr.workflow.is_none());

        let wf = ThreadWorkflow {
            stage: "grilling".into(),
            goal: "Build a durable workflow bar".into(),
            context_summary: "Checked db and models.".into(),
            difficulty: "complex".into(),
            risk: "high".into(),
            needs_grill: true,
            rationale: "Schema changes are hard to reverse.".into(),
            recommended_team_id: Some("team-dev".into()),
            recommended_team_name: Some("Engineering".into()),
            recommended_bot_ids: vec!["bot-tech-lead".into(), "bot-builder".into()],
            recommended_bot_names: vec!["Tech Lead".into(), "Builder".into()],
            team_applied: false,
            updated_at: Utc::now().to_rfc3339(),
            ..Default::default()
        };

        let updated = db.update_thread_workflow(&thr.id, Some(&wf)).unwrap().unwrap();
        assert_eq!(updated.workflow.as_ref(), Some(&wf));

        let reloaded = db.get_thread(&thr.id).unwrap().unwrap();
        assert_eq!(reloaded.workflow.as_ref(), Some(&wf));

        let cleared = db.update_thread_workflow(&thr.id, None).unwrap().unwrap();
        assert!(cleared.workflow.is_none());
    }

    #[test]
    fn test_bot_lessons_legacy_migration_adds_project_id_without_crashing() {
        let dir = std::env::temp_dir().join(format!("clankers-legacy-lessons-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("clankers.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            // Simulate a pre-project_id bot_lessons table (e.g. from origin/main 785daa4)
            conn.execute_batch(
                "
                CREATE TABLE bot_lessons (
                    id TEXT PRIMARY KEY,
                    bot_id TEXT,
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
                INSERT INTO bot_lessons
                    (id, bot_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
                VALUES
                    ('legacy-l1', NULL, 'positive', 'Preserve legacy rules', 'general', 1, 3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
                ",
            )
            .unwrap();
        }

        // Opening via Database::open must migrate project_id and create idx_bot_lessons_project cleanly
        let db = Database::open(&dir).expect("migrate legacy bot_lessons DB cleanly");
        let lessons = db.list_lessons_filtered(None, None).unwrap();
        assert_eq!(lessons.len(), 1);
        assert_eq!(lessons[0].id, "legacy-l1");
        assert_eq!(lessons[0].project_id, None);
        assert_eq!(lessons[0].applied_count, 3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_linear_connector_token_repo_mappings_and_thread_link() {
        let db = Database::open_in_memory().unwrap();

        // Connector token round-trip via encrypted credentials
        assert_eq!(db.get_connector_token("conn-linear").unwrap(), None);
        db.update_connector_credentials("conn-linear", Some("lin_api_test_secret_123".into()), None)
            .unwrap()
            .unwrap();
        assert_eq!(
            db.get_connector_token("conn-linear").unwrap().as_deref(),
            Some("lin_api_test_secret_123")
        );
        assert_eq!(
            db.get_connector_token("linear").unwrap().as_deref(),
            Some("lin_api_test_secret_123")
        );

        // Repo mappings: project mapping takes precedence over team mapping
        let team_map = db
            .upsert_linear_repo_mapping(UpsertLinearRepoMappingReq {
                linear_scope_type: "team".into(),
                linear_scope_id: "lin-team-1".into(),
                linear_scope_name: "Engineering".into(),
                project_id: None,
                repo_path: "/tmp/team-repo".into(),
                clankers_team_id: None,
                default_model: "neon".into(),
                auto_sync_status: true,
            })
            .unwrap();
        assert_eq!(team_map.repo_path, "/tmp/team-repo");
        assert_eq!(team_map.default_model, "neon");

        let resolved_team = db
            .resolve_linear_repo_mapping(Some("lin-proj-unmapped"), Some("lin-team-1"))
            .unwrap()
            .unwrap();
        assert_eq!(resolved_team.repo_path, "/tmp/team-repo");

        let _proj_map = db
            .upsert_linear_repo_mapping(UpsertLinearRepoMappingReq {
                linear_scope_type: "project".into(),
                linear_scope_id: "lin-proj-1".into(),
                linear_scope_name: "Mobile App".into(),
                project_id: None,
                repo_path: "/tmp/mobile-repo".into(),
                clankers_team_id: None,
                default_model: "hydrogen".into(),
                auto_sync_status: false,
            })
            .unwrap();
        let resolved_proj = db
            .resolve_linear_repo_mapping(Some("lin-proj-1"), Some("lin-team-1"))
            .unwrap()
            .unwrap();
        assert_eq!(resolved_proj.repo_path, "/tmp/mobile-repo");
        assert_eq!(resolved_proj.default_model, "hydrogen");
        assert!(!resolved_proj.auto_sync_status);

        assert!(db.delete_linear_repo_mapping("project", "lin-proj-1").unwrap());
        assert_eq!(db.list_linear_repo_mappings().unwrap().len(), 1);

        // Thread linking to Linear issue
        let thr = db
            .create_thread(CreateThreadReq {
                title: "ENG-42: Fix login".into(),
                slug: Some("eng-42-fix-login".into()),
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        let linked = db
            .set_thread_linear_link(
                &thr.id,
                "lin-issue-42",
                "ENG-42",
                Some("https://linear.app/acme/issue/ENG-42"),
                Some("lin-team-1"),
                Some("lin-proj-1"),
            )
            .unwrap()
            .unwrap();
        assert_eq!(linked.linear_issue_id.as_deref(), Some("lin-issue-42"));
        assert_eq!(linked.linear_issue_identifier.as_deref(), Some("ENG-42"));

        let found = db.find_thread_by_linear_issue("lin-issue-42").unwrap().unwrap();
        assert_eq!(found.id, thr.id);
        assert_eq!(db.list_threads_with_linear_issues().unwrap().len(), 1);
    }

    #[test]
    fn test_v7_remove_chief_of_staff_migration_idempotent() {
        let tmp = std::env::temp_dir().join(format!("clankers-v7-mig-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let conn = Connection::open_in_memory().unwrap();
        let db = Database {
            conn: Arc::new(Mutex::new(conn)),
            bots_dir: tmp.join("bots"),
            attachments_dir: tmp.clone(),
            secret_key: [11u8; 32],
        };
        db.init_schema().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            let ts = "2026-01-15T12:00:00Z";
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role)
                 VALUES ('bot-chief-of-staff', 'Chief of Staff', 'star', '#f69412', '', '', 1, 1, 0, 0, '', ?1, ?1, ?1, 'chief_of_staff')",
                params![ts],
            ).unwrap();
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role)
                 VALUES ('bot-builder', 'Builder', 'hexagon', '#f9670e', '', '', 1, 0, 0, 0, '', ?1, ?1, ?1, 'specialist')",
                params![ts],
            ).unwrap();
            conn.execute(
                "INSERT INTO threads (id, title, slug, topic, status, created_by_bot_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at)
                 VALUES ('thr-old', 'Old', 'old', '', 'active', 'bot-chief-of-staff', 0, 0, '', ?1, ?1, ?1)",
                params![ts],
            ).unwrap();
            conn.execute(
                "INSERT INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                 VALUES ('thr-old', 'bot-chief-of-staff', 1, ?1), ('thr-old', 'bot-builder', 0, ?1)",
                params![ts],
            ).unwrap();
        }

        // Run v7 migration twice -> removes bot-chief-of-staff cleanly, leaves bot-builder intact
        db.ensure_v7_remove_chief_of_staff().unwrap();
        db.ensure_v7_remove_chief_of_staff().unwrap();

        assert!(db.get_bot("bot-chief-of-staff").unwrap().is_none());
        assert!(db.get_bot("bot-builder").unwrap().is_some());
        let thr = db.get_thread("thr-old").unwrap().unwrap();
        assert!(thr.created_by_bot_id.is_none());
        assert_eq!(thr.participants.len(), 1);
        assert_eq!(thr.participants[0].bot_id, "bot-builder");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_linear_awaiting_inputs_crud_idempotent_answer_and_webhook_secret() {
        let db = Database::open_in_memory().unwrap();
        let thr = db
            .create_thread(CreateThreadReq {
                title: "ENG-88: Clarify pricing".into(),
                slug: Some("eng-88-pricing".into()),
                topic: None,
                participant_ids: vec!["bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        // 1. Create awaiting input
        let waiting = db
            .create_linear_awaiting_input(
                &thr.id,
                "iss-uuid-88",
                "ENG-88",
                Some("cm-q-1"),
                "Should annual billing default to 20% off?",
                vec!["maya".into()],
            )
            .unwrap();
        assert_eq!(waiting.status, "waiting");
        assert_eq!(waiting.mentioned_users, vec!["maya"]);
        assert_eq!(
            db.find_waiting_inputs_for_issue("iss-uuid-88").unwrap().len(),
            1
        );
        assert_eq!(
            db.list_linear_awaiting_inputs(Some(&thr.id), Some("waiting"))
                .unwrap()
                .len(),
            1
        );

        // 2. Atomic answer guard prevents double-triggering
        let answered = db
            .mark_linear_awaiting_answered(
                &waiting.id,
                Some("cm-a-1"),
                Some("Maya"),
                "Yes, 20% off annual.",
            )
            .unwrap()
            .expect("first mark answered succeeds");
        assert_eq!(answered.status, "answered");
        assert_eq!(answered.response_author.as_deref(), Some("Maya"));
        assert!(answered.answered_at.is_some());

        // Second call must return None (idempotent guard)
        let dup = db
            .mark_linear_awaiting_answered(&waiting.id, Some("cm-a-2"), Some("Other"), "Dup")
            .unwrap();
        assert!(dup.is_none());
        assert!(db.find_waiting_inputs_for_issue("iss-uuid-88").unwrap().is_empty());

        // 3. Cancel awaiting input
        let w2 = db
            .create_linear_awaiting_input(
                &thr.id,
                "iss-uuid-88",
                "ENG-88",
                Some("cm-q-2"),
                "Second question?",
                vec![],
            )
            .unwrap();
        let cancelled = db.cancel_linear_awaiting_input(&w2.id).unwrap().unwrap();
        assert_eq!(cancelled.status, "cancelled");

        // 4. Encrypted Linear webhook signing secret roundtrip + clear
        assert!(db.get_linear_webhook_secret().unwrap().is_none());
        db.set_linear_webhook_secret(Some("lin_wh_secret_abc123")).unwrap();
        assert_eq!(
            db.get_linear_webhook_secret().unwrap().as_deref(),
            Some("lin_wh_secret_abc123")
        );
        // Verify raw row is encrypted at rest
        {
            let conn = db.conn.lock().unwrap();
            let raw: String = conn
                .query_row(
                    "SELECT value_json FROM settings WHERE key = 'linear_webhook_secret'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(raw.contains("enc:v1:"));
            assert!(!raw.contains("lin_wh_secret_abc123"));
        }
        db.set_linear_webhook_secret(None).unwrap();
        assert!(db.get_linear_webhook_secret().unwrap().is_none());
    }

    #[test]
    fn test_bot_triggers_job_runs_and_workspace_skills() {
        let db = Database::open_in_memory().unwrap();
        let bot = db.get_bot("bot-builder").unwrap().unwrap();

        // 1. Create webhook trigger with encrypted secret
        let wh = db
            .create_bot_trigger(
                &bot.id,
                CreateBotTriggerReq {
                    name: "Deploy Hook".into(),
                    kind: "webhook".into(),
                    enabled: true,
                    prompt_template: "Inspect deploy payload: {{payload}}".into(),
                    interval_minutes: 60,
                    webhook_secret: Some("wh_secret_xyz".into()),
                    query_type: None,
                    query_config: None,
                    only_on_change: false,
                },
            )
            .unwrap();
        assert!(wh.has_secret);
        assert!(wh.webhook_url.as_deref().unwrap().contains(&wh.id));
        assert_eq!(
            db.get_bot_trigger_secret(&wh.id).unwrap().as_deref(),
            Some("wh_secret_xyz")
        );

        // 2. Query trigger requires query_type
        assert!(db
            .create_bot_trigger(
                &bot.id,
                CreateBotTriggerReq {
                    name: "Bad Query".into(),
                    kind: "query".into(),
                    enabled: true,
                    prompt_template: "Check {{query_result}}".into(),
                    interval_minutes: 15,
                    webhook_secret: None,
                    query_type: None,
                    query_config: None,
                    only_on_change: true,
                },
            )
            .is_err());

        let q = db
            .create_bot_trigger(
                &bot.id,
                CreateBotTriggerReq {
                    name: "Status Poll".into(),
                    kind: "query".into(),
                    enabled: true,
                    prompt_template: "Review: {{query_result}}".into(),
                    interval_minutes: 15,
                    webhook_secret: None,
                    query_type: Some("http".into()),
                    query_config: Some(serde_json::json!({ "url": "https://example.com/health" })),
                    only_on_change: true,
                },
            )
            .unwrap();
        assert_eq!(q.query_type.as_deref(), Some("http"));
        assert!(q.only_on_change);
        assert_eq!(db.list_bot_triggers(&bot.id).unwrap().len(), 2);
        assert_eq!(db.list_all_enabled_scheduled_triggers().unwrap().len(), 1);

        db.mark_bot_trigger_ran(&q.id, Some("abc123hash")).unwrap();
        let q_after = db.get_bot_trigger(&q.id).unwrap().unwrap();
        assert_eq!(q_after.last_query_hash.as_deref(), Some("abc123hash"));
        assert!(q_after.last_run_at.is_some());

        // 3. Job run lifecycle
        let run = db
            .create_bot_job_run(&bot.id, Some(&wh.id), &wh.name, "webhook", "payload input")
            .unwrap();
        assert_eq!(run.status, "running");
        let done = db
            .finish_bot_job_run(&run.id, "completed", "All checks green", None, 420)
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "completed");
        assert_eq!(done.duration_ms, Some(420));
        let runs = db.list_bot_job_runs(&bot.id, 40).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].id, run.id);

        // 4. Workspace skills across bots
        let s1 = db
            .create_skill(
                "bot-builder",
                CreateSkillReq {
                    name: "deep-audit".into(),
                    description: "Run thorough security & diff audit".into(),
                    instructions: "Inspect every changed file carefully.".into(),
                },
            )
            .unwrap();
        let s2 = db
            .create_skill(
                "bot-tech-lead",
                CreateSkillReq {
                    name: "rfc-writer".into(),
                    description: "Write concise technical RFC".into(),
                    instructions: "Include trade-offs and rollback plan.".into(),
                },
            )
            .unwrap();
        let all_skills = db.list_all_skills().unwrap();
        assert!(all_skills.iter().any(|ws| ws.skill.id == s1.id && ws.bot_name == "Builder"));
        assert!(all_skills.iter().any(|ws| ws.skill.id == s2.id && ws.bot_name == "Tech Lead"));

        let by_ids = db.get_skills_by_ids(&[s1.id.clone(), s2.id.clone()]).unwrap();
        assert_eq!(by_ids.len(), 2);

        assert!(db.delete_bot_trigger(&wh.id).unwrap());
    }
}
