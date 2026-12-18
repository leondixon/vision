use crate::swarm::mentions::parse_post;
use crate::swarm::types::{
    BackendKind, BoardMessage, Channel, GraphEdge, GraphNode, LiveStatus, Member, MemberActivity,
    MemberState, ModelFamily, PlanGoal, ScreenshotRef, SwarmGraph, SwarmMeta, SwarmOverview,
    SwarmPlan, TaskProgress, TeamCard, ThreadProgress, TokenUsage, WorkspaceMode,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;

pub struct SwarmStore {
    conn: Mutex<Connection>,
}

impl SwarmStore {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create swarm db dir: {}", e))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("open swarm sqlite: {}", e))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| format!("pragma: {}", e))?;

        let store = Self {
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS channels (
                name TEXT PRIMARY KEY,
                topic TEXT NOT NULL DEFAULT '',
                created_by TEXT NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS members (
                name TEXT PRIMARY KEY,
                role TEXT NOT NULL DEFAULT 'clanker',
                group_name TEXT,
                added_by TEXT NOT NULL,
                backend TEXT NOT NULL,
                model TEXT NOT NULL,
                effort TEXT,
                workspace_mode TEXT NOT NULL,
                workspace_path TEXT NOT NULL,
                git_branch TEXT,
                state TEXT NOT NULL,
                session_id TEXT,
                channels_json TEXT NOT NULL DEFAULT '[\"main\"]',
                default_channel TEXT NOT NULL DEFAULT 'main',
                mentions_only INTEGER NOT NULL DEFAULT 1,
                last_read_seq INTEGER NOT NULL DEFAULT 0,
                last_post_seq INTEGER,
                last_post_at TEXT,
                last_error TEXT,
                quota_exhausted INTEGER NOT NULL DEFAULT 0,
                activity_json TEXT,
                usage_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS board (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                channel TEXT NOT NULL DEFAULT 'main',
                author TEXT NOT NULL,
                text TEXT NOT NULL,
                mentions_json TEXT NOT NULL DEFAULT '[]',
                channel_mentions_json TEXT NOT NULL DEFAULT '[]',
                seq_refs_json TEXT NOT NULL DEFAULT '[]',
                is_done INTEGER NOT NULL DEFAULT 0,
                is_stall INTEGER NOT NULL DEFAULT 0,
                screenshots_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_board_channel ON board(channel);
            CREATE INDEX IF NOT EXISTS idx_board_author ON board(author);
            ",
        )
        .map_err(|e| format!("migrate: {}", e))?;

        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR IGNORE INTO channels (name, topic, created_by, archived, created_at)
             VALUES ('main', 'Main swarm channel', 'coordinator', 0, ?1)",
            params![now],
        )
        .map_err(|e| format!("seed main channel: {}", e))?;

        Ok(())
    }

    pub fn init_meta(
        &self,
        id: &str,
        title: &str,
        repo_root: &str,
        chat_id: Option<&str>,
    ) -> Result<SwarmMeta, String> {
        let now_str = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().unwrap();
            let pairs = [
                ("id", id.to_string()),
                ("repo_root", repo_root.to_string()),
                ("status", "live".to_string()),
                ("updated_at", now_str.clone()),
            ];
            for (k, v) in pairs {
                conn.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![k, v],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(cid) = chat_id {
                conn.execute(
                    "INSERT INTO meta (key, value) VALUES ('chat_id', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![cid],
                )
                .map_err(|e| e.to_string())?;
            }
            conn.execute(
                "INSERT OR IGNORE INTO meta (key, value) VALUES ('title', ?1)",
                params![title],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT OR IGNORE INTO meta (key, value) VALUES ('created_at', ?1)",
                params![now_str],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_meta()
    }

    pub fn get_meta(&self) -> Result<SwarmMeta, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT key, value FROM meta")
            .map_err(|e| e.to_string())?;
        let mut map = HashMap::new();
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (k, v) = row.map_err(|e| e.to_string())?;
            map.insert(k, v);
        }
        let head_seq: i64 = conn
            .query_row("SELECT COALESCE(MAX(seq), 0) FROM board", [], |r| r.get(0))
            .unwrap_or(0);
        let active_members: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM members WHERE state != 'killed'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let created_at = map
            .get("created_at")
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(Utc::now);
        let updated_at = map
            .get("updated_at")
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(Utc::now);

        let live_status = map
            .remove("live_status")
            .and_then(|s| serde_json::from_str::<LiveStatus>(&s).ok());

        Ok(SwarmMeta {
            id: map.remove("id").unwrap_or_default(),
            title: map
                .remove("title")
                .unwrap_or_else(|| "Untitled swarm".to_string()),
            repo_root: map.remove("repo_root").unwrap_or_default(),
            chat_id: map.remove("chat_id").filter(|s| !s.is_empty()),
            status: map.remove("status").unwrap_or_else(|| "live".to_string()),
            live_status,
            head_seq,
            active_members: active_members.max(0) as usize,
            created_at,
            updated_at,
        })
    }

    pub fn set_title(&self, title: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('title', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![title],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('updated_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_status(&self, status: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('status', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![status],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('updated_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_live_status(&self, text: &str) -> Result<Option<LiveStatus>, String> {
        let normalized = normalize_live_status_text(text);
        let conn = self.conn.lock().unwrap();
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let result = if normalized.is_empty() {
            conn.execute("DELETE FROM meta WHERE key = 'live_status'", [])
                .map_err(|e| e.to_string())?;
            None
        } else {
            let live_status = LiveStatus {
                text: normalized,
                updated_at: now,
            };
            let json = serde_json::to_string(&live_status).map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO meta (key, value) VALUES ('live_status', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json],
            )
            .map_err(|e| e.to_string())?;
            Some(live_status)
        };
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('updated_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![now_str],
        )
        .map_err(|e| e.to_string())?;
        Ok(result)
    }

    pub fn set_plan(&self, plan: &SwarmPlan) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(plan).map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('plan', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('updated_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_plan(&self) -> SwarmPlan {
        let conn = self.conn.lock().unwrap();
        let raw: Option<String> = conn
            .query_row("SELECT value FROM meta WHERE key = 'plan'", [], |r| r.get(0))
            .optional()
            .unwrap_or(None);
        raw.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn head_seq(&self) -> i64 {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM board", [], |r| r.get(0))
            .unwrap_or(0)
    }

    // --- Channels ---

    pub fn create_channel(
        &self,
        name: &str,
        topic: &str,
        created_by: &str,
    ) -> Result<Channel, String> {
        let now = Utc::now();
        {
            let conn = self.conn.lock().unwrap();
            let exists: bool = conn
                .query_row(
                    "SELECT 1 FROM channels WHERE name = ?1",
                    params![name],
                    |_| Ok(true),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .unwrap_or(false);
            if exists {
                return Err(format!("channel '{}' already exists", name));
            }
            conn.execute(
                "INSERT INTO channels (name, topic, created_by, archived, created_at)
                 VALUES (?1, ?2, ?3, 0, ?4)",
                params![name, topic, created_by, now.to_rfc3339()],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_channel(name)?
            .ok_or_else(|| format!("channel '{}' disappeared", name))
    }

    pub fn archive_channel(&self, name: &str) -> Result<Channel, String> {
        if name == "main" {
            return Err("cannot archive channel 'main'".to_string());
        }
        {
            let conn = self.conn.lock().unwrap();
            let updated = conn
                .execute(
                    "UPDATE channels SET archived = 1 WHERE name = ?1",
                    params![name],
                )
                .map_err(|e| e.to_string())?;
            if updated == 0 {
                return Err(format!("channel '{}' not found", name));
            }
        }
        self.get_channel(name)?
            .ok_or_else(|| format!("channel '{}' not found", name))
    }

    pub fn get_channel(&self, name: &str) -> Result<Option<Channel>, String> {
        let channels = self.list_channels()?;
        Ok(channels.into_iter().find(|c| c.name == name))
    }

    pub fn list_channels(&self) -> Result<Vec<Channel>, String> {
        let members = self.list_members(false)?;
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT name, topic, created_by, archived, created_at FROM channels ORDER BY created_at ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let name: String = r.get(0)?;
                let topic: String = r.get(1)?;
                let created_by: String = r.get(2)?;
                let archived: i64 = r.get(3)?;
                let created_at: String = r.get(4)?;
                Ok((name, topic, created_by, archived != 0, created_at))
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for row in rows {
            let (name, topic, created_by, archived, created_at_s) =
                row.map_err(|e| e.to_string())?;
            let subscribers: Vec<String> = members
                .iter()
                .filter(|m| m.state != MemberState::Killed)
                .filter(|m| name == "main" || m.channels.iter().any(|c| c == &name))
                .map(|m| m.name.clone())
                .collect();
            let created_at = DateTime::parse_from_rfc3339(&created_at_s)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            out.push(Channel {
                name,
                topic,
                created_by,
                archived,
                subscribers,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn archived_channel_names(&self) -> Vec<String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = match conn.prepare("SELECT name FROM channels WHERE archived = 1") {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([], |r| r.get::<_, String>(0))
            .ok()
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    // --- Members ---

    pub fn insert_member(&self, member: &Member) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let channels_json = serde_json::to_string(&member.channels).map_err(|e| e.to_string())?;
        let usage_json = serde_json::to_string(&member.usage).map_err(|e| e.to_string())?;
        let activity_json = member
            .activity
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO members (
                name, role, group_name, added_by, backend, model, effort,
                workspace_mode, workspace_path, git_branch, state, session_id,
                channels_json, default_channel, mentions_only, last_read_seq,
                last_post_seq, last_post_at, last_error, quota_exhausted,
                activity_json, usage_json, created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16,
                ?17, ?18, ?19, ?20,
                ?21, ?22, ?23, ?24
             )",
            params![
                member.name,
                member.role,
                member.group_name,
                member.added_by,
                member.backend.as_str(),
                member.model,
                member.effort,
                member.workspace_mode.as_str(),
                member.workspace_path,
                member.git_branch,
                member.state.as_str(),
                member.session_id,
                channels_json,
                member.default_channel,
                if member.mentions_only { 1 } else { 0 },
                member.last_read_seq,
                member.last_post_seq,
                member.last_post_at.map(|d| d.to_rfc3339()),
                member.last_error,
                if member.quota_exhausted { 1 } else { 0 },
                activity_json,
                usage_json,
                member.created_at.to_rfc3339(),
                member.updated_at.to_rfc3339(),
            ],
        )
        .map_err(|e| format!("insert member '{}': {}", member.name, e))?;
        Ok(())
    }

    pub fn get_member(&self, name: &str) -> Result<Option<Member>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT * FROM members WHERE name = ?1")
            .map_err(|e| e.to_string())?;
        stmt.query_row(params![name], row_to_member)
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn list_members(&self, include_killed: bool) -> Result<Vec<Member>, String> {
        let conn = self.conn.lock().unwrap();
        let sql = if include_killed {
            "SELECT * FROM members ORDER BY created_at ASC"
        } else {
            "SELECT * FROM members WHERE state != 'killed' ORDER BY created_at ASC"
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], row_to_member)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn update_member_state(
        &self,
        name: &str,
        state: MemberState,
        last_error: Option<String>,
        quota_exhausted: bool,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE members
             SET state = ?1, last_error = ?2, quota_exhausted = ?3, updated_at = ?4
             WHERE name = ?5",
            params![
                state.as_str(),
                last_error,
                if quota_exhausted { 1 } else { 0 },
                now,
                name
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_member_session(&self, name: &str, session_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE members SET session_id = ?1, updated_at = ?2 WHERE name = ?3",
            params![session_id, now, name],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_member_activity(
        &self,
        name: &str,
        activity: Option<&MemberActivity>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let json = activity
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE members SET activity_json = ?1, updated_at = ?2 WHERE name = ?3",
            params![json, now, name],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_member_read_seq(&self, name: &str, seq: i64) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE members SET last_read_seq = MAX(last_read_seq, ?1) WHERE name = ?2",
            params![seq, name],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn add_member_usage(&self, name: &str, delta: &TokenUsage) -> Result<TokenUsage, String> {
        let mut usage = self
            .get_member(name)?
            .map(|m| m.usage)
            .unwrap_or_default();
        usage.input_tokens += delta.input_tokens;
        usage.output_tokens += delta.output_tokens;
        usage.cache_read_tokens += delta.cache_read_tokens;
        usage.thinking_tokens += delta.thinking_tokens;
        usage.cost_usd += delta.cost_usd;
        usage.turns += delta.turns;

        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(&usage).map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE members SET usage_json = ?1, updated_at = ?2 WHERE name = ?3",
            params![json, now, name],
        )
        .map_err(|e| e.to_string())?;
        Ok(usage)
    }

    pub fn update_member_model(
        &self,
        name: &str,
        backend: BackendKind,
        model: &str,
        effort: Option<&str>,
        reset_session: bool,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        if reset_session {
            conn.execute(
                "UPDATE members
                 SET backend = ?1, model = ?2, effort = ?3, session_id = NULL,
                     quota_exhausted = 0, last_error = NULL, updated_at = ?4
                 WHERE name = ?5",
                params![backend.as_str(), model, effort, now, name],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE members
                 SET backend = ?1, model = ?2, effort = ?3,
                     quota_exhausted = 0, last_error = NULL, updated_at = ?4
                 WHERE name = ?5",
                params![backend.as_str(), model, effort, now, name],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn update_member_channels(&self, name: &str, channels: &[String]) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(channels).map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE members SET channels_json = ?1, updated_at = ?2 WHERE name = ?3",
            params![json, now, name],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn mark_running_as_stopped(&self) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE members SET state = 'stopped', activity_json = NULL, updated_at = ?1
             WHERE state IN ('working', 'waiting')",
            params![now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // --- Board ---

    pub fn post_message(
        &self,
        author: &str,
        channel: &str,
        text: &str,
    ) -> Result<BoardMessage, String> {
        {
            let conn = self.conn.lock().unwrap();
            let archived: Option<i64> = conn
                .query_row(
                    "SELECT archived FROM channels WHERE name = ?1",
                    params![channel],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            match archived {
                None => return Err(format!("channel '{}' does not exist", channel)),
                Some(1) => return Err(format!("channel '{}' is archived", channel)),
                _ => {}
            }
        }

        let mut preview = parse_post(0, author, text)?;
        let now = Utc::now();
        let now_str = now.to_rfc3339();

        let seq = {
            let conn = self.conn.lock().unwrap();
            // Keep only mentions targeting real active members/groups, `coordinator`, or `all`
            // (prevents prose tokens like `@2x` or `@mentions` from recording phantom mentions).
            if !preview.mentions.is_empty() {
                let mut known: std::collections::HashSet<String> =
                    ["all".to_string(), "coordinator".to_string()]
                        .into_iter()
                        .collect();
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT name, group_name FROM members WHERE state != 'killed'",
                ) {
                    if let Ok(rows) = stmt.query_map([], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
                    }) {
                        for row in rows.flatten() {
                            known.insert(row.0);
                            if let Some(g) = row.1 {
                                known.insert(g);
                            }
                        }
                    }
                }
                preview.mentions.retain(|m| known.contains(m));
            }
            let mentions_json =
                serde_json::to_string(&preview.mentions).map_err(|e| e.to_string())?;
            let ch_mentions_json =
                serde_json::to_string(&preview.channel_mentions).map_err(|e| e.to_string())?;
            let seq_refs_json =
                serde_json::to_string(&preview.seq_refs).map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT INTO board (
                    channel, author, text, mentions_json, channel_mentions_json,
                    seq_refs_json, is_done, is_stall, screenshots_json, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '[]', ?9)",
                params![
                    channel,
                    author,
                    text,
                    mentions_json,
                    ch_mentions_json,
                    seq_refs_json,
                    if preview.is_done { 1 } else { 0 },
                    if preview.is_stall { 1 } else { 0 },
                    now_str,
                ],
            )
            .map_err(|e| e.to_string())?;

            let seq = conn.last_insert_rowid();

            let mut shots = preview.screenshots;
            for s in &mut shots {
                s.seq = seq;
                s.created_at = now;
            }
            if !shots.is_empty() {
                let shots_json = serde_json::to_string(&shots).map_err(|e| e.to_string())?;
                conn.execute(
                    "UPDATE board SET screenshots_json = ?1 WHERE seq = ?2",
                    params![shots_json, seq],
                )
                .map_err(|e| e.to_string())?;
            }

            let _ = conn.execute(
                "UPDATE members
                 SET last_post_seq = ?1, last_post_at = ?2, last_read_seq = MAX(last_read_seq, ?1)
                 WHERE name = ?3",
                params![seq, now_str, author],
            );

            let _ = conn.execute(
                "INSERT INTO meta (key, value) VALUES ('updated_at', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![now_str],
            );

            seq
        };

        self.get_message(seq)?
            .ok_or_else(|| "inserted board message disappeared".to_string())
    }

    pub fn get_message(&self, seq: i64) -> Result<Option<BoardMessage>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT * FROM board WHERE seq = ?1")
            .map_err(|e| e.to_string())?;
        stmt.query_row(params![seq], row_to_message)
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn read_board(
        &self,
        since: Option<i64>,
        seqs: Option<&[i64]>,
        channel: Option<&str>,
        allowed_channels: Option<&[String]>,
        author: Option<&str>,
        search: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Vec<BoardMessage>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT * FROM board ORDER BY seq ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], row_to_message)
            .map_err(|e| e.to_string())?;

        let search_lower = search.map(|s| s.to_ascii_lowercase());
        let mut out = Vec::new();
        for r in rows {
            let msg = r.map_err(|e| e.to_string())?;
            if let Some(s) = since {
                if msg.seq <= s {
                    continue;
                }
            }
            if let Some(target_seqs) = seqs {
                if !target_seqs.contains(&msg.seq) {
                    continue;
                }
            }
            if let Some(ch) = channel {
                if ch != "*" && msg.channel != ch {
                    continue;
                }
            } else if let Some(allowed) = allowed_channels {
                if msg.channel != "main" && !allowed.iter().any(|c| c == &msg.channel) {
                    continue;
                }
            }
            if let Some(a) = author {
                if msg.author != a {
                    continue;
                }
            }
            if let Some(ref q) = search_lower {
                let hay =
                    format!("{} {} {}", msg.author, msg.channel, msg.text).to_ascii_lowercase();
                if !hay.contains(q) {
                    continue;
                }
            }
            out.push(msg);
        }

        if let Some(lim) = limit {
            if out.len() > lim {
                out.truncate(lim);
            }
        }
        Ok(out)
    }

    // --- Computed UI Views (Overview & Graph) ---

    pub fn build_overview(&self) -> Result<SwarmOverview, String> {
        let meta = self.get_meta()?;
        let plan = self.get_plan();
        let all_members = self.list_members(true)?;
        let messages = self.read_board(None, None, Some("*"), None, None, None, None)?;

        let member_map: HashMap<&str, &Member> =
            all_members.iter().map(|m| (m.name.as_str(), m)).collect();

        let mut last_done_by_author: HashMap<&str, i64> = HashMap::new();
        let mut last_post_by_author: HashMap<&str, &BoardMessage> = HashMap::new();
        let mut screenshots: Vec<ScreenshotRef> = Vec::new();

        for msg in &messages {
            last_post_by_author.insert(msg.author.as_str(), msg);
            if msg.is_done {
                last_done_by_author.insert(msg.author.as_str(), msg.seq);
            }
            screenshots.extend(msg.screenshots.clone());
        }

        let mut threads_out = Vec::new();
        let mut total_tasks = 0usize;
        let mut done_tasks = 0usize;

        if !plan.threads.is_empty() {
            for t in &plan.threads {
                let mut task_items = Vec::new();
                let mut t_done = 0usize;
                for member_name in &t.tasks {
                    let desc = plan
                        .tasks
                        .get(member_name)
                        .cloned()
                        .unwrap_or_else(|| member_name.clone());
                    let last_done = last_done_by_author.get(member_name.as_str()).copied();
                    let state = member_map.get(member_name.as_str()).map(|m| m.state);
                    let is_done = last_done.is_some();
                    if is_done {
                        t_done += 1;
                    }
                    task_items.push(TaskProgress {
                        member: member_name.clone(),
                        description: desc,
                        done: is_done,
                        state,
                        last_done_seq: last_done,
                    });
                }
                let t_total = task_items.len();
                total_tasks += t_total;
                done_tasks += t_done;

                let status = if t_total > 0 && t_done == t_total {
                    "done"
                } else if t_done > 0
                    || task_items
                        .iter()
                        .any(|ti| ti.state == Some(MemberState::Working))
                {
                    "in_progress"
                } else {
                    "pending"
                };

                threads_out.push(ThreadProgress {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    goal: t.goal.clone(),
                    status: status.to_string(),
                    done_count: t_done,
                    total_count: t_total,
                    tasks: task_items,
                });
            }
        } else {
            let mut task_items = Vec::new();
            for m in &all_members {
                let last_done = last_done_by_author.get(m.name.as_str()).copied();
                let is_done = last_done.is_some();
                if is_done {
                    done_tasks += 1;
                }
                total_tasks += 1;
                task_items.push(TaskProgress {
                    member: m.name.clone(),
                    description: plan
                        .tasks
                        .get(&m.name)
                        .cloned()
                        .unwrap_or_else(|| format!("{} ({})", m.role, m.model)),
                    done: is_done,
                    state: Some(m.state),
                    last_done_seq: last_done,
                });
            }
            if !task_items.is_empty() {
                let status = if done_tasks == total_tasks {
                    "done"
                } else if all_members.iter().any(|m| m.state == MemberState::Working) {
                    "in_progress"
                } else {
                    "pending"
                };
                threads_out.push(ThreadProgress {
                    id: "default".to_string(),
                    title: "Swarm lanes".to_string(),
                    goal: meta.title.clone(),
                    status: status.to_string(),
                    done_count: done_tasks,
                    total_count: total_tasks,
                    tasks: task_items,
                });
            }
        }

        let mut team = Vec::new();
        let coord_summary = last_post_by_author
            .get("coordinator")
            .map(|m| truncate_line(&m.text, 90))
            .unwrap_or_else(|| "Coordinating swarm".to_string());
        team.push(TeamCard {
            name: "coordinator".to_string(),
            role: "coordinator".to_string(),
            backend: BackendKind::Agy,
            model: "host".to_string(),
            family: ModelFamily::Other,
            state: if meta.status == "done" {
                MemberState::Waiting
            } else {
                MemberState::Working
            },
            summary: coord_summary,
            activity: None,
        });

        let mut active_member_count = 1usize;
        for m in &all_members {
            if m.state == MemberState::Killed {
                continue;
            }
            active_member_count += 1;
            let summary = if let Some(ref act) = m.activity {
                format!("{}: {}", act.kind, truncate_line(&act.detail, 70))
            } else if let Some(last) = last_post_by_author.get(m.name.as_str()) {
                truncate_line(&last.text, 90)
            } else if let Some(ref err) = m.last_error {
                format!("Error: {}", truncate_line(err, 75))
            } else {
                format!("{} on {}", m.state.as_str(), m.model)
            };
            team.push(TeamCard {
                name: m.name.clone(),
                role: m.role.clone(),
                backend: m.backend,
                model: m.model.clone(),
                family: m.family,
                state: m.state,
                summary,
                activity: m.activity.clone(),
            });
        }

        let goal = if !plan.goal.title.is_empty() {
            plan.goal
        } else {
            PlanGoal {
                title: meta.title.clone(),
                line: format!(
                    "{} active member(s), {} board post(s)",
                    active_member_count, meta.head_seq
                ),
            }
        };

        Ok(SwarmOverview {
            title: meta.title,
            status: meta.status,
            live_status: meta.live_status,
            goal,
            tasks_done: done_tasks,
            tasks_total: total_tasks,
            threads: threads_out,
            team,
            screenshots,
            board_count: meta.head_seq,
            active_member_count,
        })
    }

    pub fn build_graph(&self) -> Result<SwarmGraph, String> {
        let all_members = self.list_members(true)?;
        let messages = self.read_board(None, None, Some("*"), None, None, None, None)?;

        let mut post_counts: HashMap<String, usize> = HashMap::new();
        let mut mention_edges: BTreeMap<(String, String), (usize, i64)> = BTreeMap::new();

        for msg in &messages {
            *post_counts.entry(msg.author.clone()).or_insert(0) += 1;
            for target in &msg.mentions {
                if target == "all" {
                    continue;
                }
                let entry = mention_edges
                    .entry((msg.author.clone(), target.clone()))
                    .or_insert((0, 0));
                entry.0 += 1;
                entry.1 = entry.1.max(msg.seq);
            }
        }

        let mut nodes = vec![GraphNode {
            id: "coordinator".to_string(),
            label: "Coordinator".to_string(),
            role: "coordinator".to_string(),
            backend: BackendKind::Agy,
            model: "host".to_string(),
            family: ModelFamily::Other,
            state: MemberState::Working,
            added_by: String::new(),
            group_name: None,
            post_count: *post_counts.get("coordinator").unwrap_or(&0),
        }];

        let mut edges = Vec::new();
        for m in &all_members {
            nodes.push(GraphNode {
                id: m.name.clone(),
                label: m.name.clone(),
                role: m.role.clone(),
                backend: m.backend,
                model: m.model.clone(),
                family: m.family,
                state: m.state,
                added_by: m.added_by.clone(),
                group_name: m.group_name.clone(),
                post_count: *post_counts.get(&m.name).unwrap_or(&0),
            });
            edges.push(GraphEdge {
                from: m.added_by.clone(),
                to: m.name.clone(),
                kind: "spawn".to_string(),
                count: 1,
                last_seq: None,
            });
        }

        for ((from, to), (count, last_seq)) in mention_edges {
            edges.push(GraphEdge {
                from,
                to,
                kind: "mention".to_string(),
                count,
                last_seq: Some(last_seq),
            });
        }

        Ok(SwarmGraph { nodes, edges })
    }
}

fn normalize_live_status_text(text: &str) -> String {
    let collapsed: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = collapsed.join(" ");
    let max = 400;
    if joined.chars().count() <= max {
        joined
    } else {
        let mut s: String = joined.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn truncate_line(text: &str, max: usize) -> String {
    let first = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if first.chars().count() <= max {
        first.to_string()
    } else {
        let mut s: String = first.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn row_to_member(r: &rusqlite::Row<'_>) -> rusqlite::Result<Member> {
    let backend_s: String = r.get("backend")?;
    let model: String = r.get("model")?;
    let backend = BackendKind::from_str_opt(&backend_s).unwrap_or(BackendKind::Agy);
    let ws_mode_s: String = r.get("workspace_mode")?;
    let state_s: String = r.get("state")?;
    let channels_json: String = r.get("channels_json")?;
    let activity_json: Option<String> = r.get("activity_json")?;
    let usage_json: String = r.get("usage_json")?;
    let created_s: String = r.get("created_at")?;
    let updated_s: String = r.get("updated_at")?;
    let last_post_at_s: Option<String> = r.get("last_post_at")?;

    Ok(Member {
        name: r.get("name")?,
        role: r.get("role")?,
        group_name: r.get("group_name")?,
        added_by: r.get("added_by")?,
        backend,
        family: ModelFamily::from_model(&model, backend),
        model,
        effort: r.get("effort")?,
        workspace_mode: WorkspaceMode::from_str_opt(&ws_mode_s).unwrap_or_default(),
        workspace_path: r.get("workspace_path")?,
        git_branch: r.get("git_branch")?,
        state: MemberState::from_str_opt(&state_s).unwrap_or(MemberState::Stopped),
        session_id: r.get("session_id")?,
        channels: serde_json::from_str(&channels_json).unwrap_or_else(|_| vec!["main".to_string()]),
        default_channel: r.get("default_channel")?,
        mentions_only: r.get::<_, i64>("mentions_only")? != 0,
        last_read_seq: r.get("last_read_seq")?,
        last_post_seq: r.get("last_post_seq")?,
        last_post_at: last_post_at_s
            .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
            .map(|d| d.with_timezone(&Utc)),
        last_error: r.get("last_error")?,
        quota_exhausted: r.get::<_, i64>("quota_exhausted")? != 0,
        activity: activity_json.and_then(|s| serde_json::from_str(&s).ok()),
        usage: serde_json::from_str(&usage_json).unwrap_or_default(),
        created_at: DateTime::parse_from_rfc3339(&created_s)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        updated_at: DateTime::parse_from_rfc3339(&updated_s)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

fn row_to_message(r: &rusqlite::Row<'_>) -> rusqlite::Result<BoardMessage> {
    let mentions_json: String = r.get("mentions_json")?;
    let ch_mentions_json: String = r.get("channel_mentions_json")?;
    let seq_refs_json: String = r.get("seq_refs_json")?;
    let shots_json: String = r.get("screenshots_json")?;
    let created_s: String = r.get("created_at")?;

    Ok(BoardMessage {
        seq: r.get("seq")?,
        channel: r.get("channel")?,
        author: r.get("author")?,
        text: r.get("text")?,
        mentions: serde_json::from_str(&mentions_json).unwrap_or_default(),
        channel_mentions: serde_json::from_str(&ch_mentions_json).unwrap_or_default(),
        seq_refs: serde_json::from_str(&seq_refs_json).unwrap_or_default(),
        is_done: r.get::<_, i64>("is_done")? != 0,
        is_stall: r.get::<_, i64>("is_stall")? != 0,
        screenshots: serde_json::from_str(&shots_json).unwrap_or_default(),
        created_at: DateTime::parse_from_rfc3339(&created_s)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}
