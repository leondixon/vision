use crate::models::*;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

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
    let single_line: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = single_line.chars().collect();
    if chars.len() <= max_chars {
        return single_line;
    }
    let lower_line = single_line.to_lowercase();
    let lower_q = query.trim().to_lowercase();
    let match_char_idx = if !lower_q.is_empty() {
        lower_line
            .find(&lower_q)
            .map(|byte_idx| lower_line[..byte_idx].chars().count())
            .unwrap_or(0)
    } else {
        0
    };
    let half = max_chars / 2;
    let start = match_char_idx.saturating_sub(half);
    let end = (start + max_chars).min(chars.len());
    let start = end.saturating_sub(max_chars);
    let mut snippet: String = chars[start..end].iter().collect();
    if start > 0 {
        snippet = format!("…{snippet}");
    }
    if end < chars.len() {
        snippet.push('…');
    }
    snippet
}

fn preview_from_content(content: &str, attachments: &[Attachment]) -> String {
    let trimmed: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let base = if !trimmed.is_empty() {
        trimmed
    } else if !attachments.is_empty() {
        let names: Vec<&str> = attachments.iter().map(|a| a.original_name.as_str()).collect();
        format!("[Attached: {}]", names.join(", "))
    } else {
        String::new()
    };
    let chars: Vec<char> = base.chars().collect();
    if chars.len() <= 120 {
        base
    } else {
        let mut s: String = chars[..119].iter().collect();
        s.push('…');
        s
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedAcpSession {
    pub chat_id: String,
    pub agent_id: String,
    pub cwd: String,
    pub session_id: String,
    pub sent_message_ids: Vec<String>,
    pub model: String,
    pub last_context_size: Option<u64>,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    pub attachments_dir: PathBuf,
    pub worktrees_dir: PathBuf,
}

impl Database {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("create data dir: {e}"))?;
        let attachments_dir = data_dir.join("attachments");
        fs::create_dir_all(&attachments_dir)
            .map_err(|e| format!("create attachments dir: {e}"))?;
        let worktrees_dir = data_dir.join("worktrees");
        fs::create_dir_all(&worktrees_dir)
            .map_err(|e| format!("create worktrees dir: {e}"))?;
        let db_path = data_dir.join("clankers.db");
        let conn = Connection::open(&db_path).map_err(|e| format!("open db: {e}"))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            attachments_dir,
            worktrees_dir,
        };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| format!("open in-memory db: {e}"))?;
        let attachments_dir = std::env::temp_dir().join(format!("clankers-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&attachments_dir)
            .map_err(|e| format!("create temp attachments dir: {e}"))?;
        let worktrees_dir =
            std::env::temp_dir().join(format!("clankers-test-worktrees-{}", Uuid::new_v4()));
        fs::create_dir_all(&worktrees_dir)
            .map_err(|e| format!("create temp worktrees dir: {e}"))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            attachments_dir,
            worktrees_dir,
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            PRAGMA foreign_keys = ON;
            PRAGMA journal_mode = WAL;

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                path TEXT NOT NULL,
                color TEXT NOT NULL DEFAULT '#1884fc',
                default_branch TEXT,
                default_use_worktree INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS chats (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                title_locked INTEGER NOT NULL DEFAULT 0,
                topic_divergence_json TEXT,
                dismissed_divergence_message_id TEXT,
                model TEXT NOT NULL DEFAULT 'neon',
                agent_id TEXT NOT NULL DEFAULT 'agy',
                project_id TEXT,
                branch TEXT,
                worktree_path TEXT,
                handoff_from_chat_id TEXT,
                parent_chat_id TEXT,
                quoted_text TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                archived INTEGER NOT NULL DEFAULT 0,
                context_usage_json TEXT,
                created_by TEXT,
                inbox_state TEXT,
                inbox_badge TEXT,
                inbox_summary TEXT,
                inbox_draft_prompt TEXT,
                inbox_context_json TEXT,
                last_message_preview TEXT NOT NULL DEFAULT '',
                last_message_at TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS chat_messages (
                id TEXT PRIMARY KEY,
                chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
                role TEXT NOT NULL,
                content TEXT NOT NULL DEFAULT '',
                model TEXT,
                attachments_json TEXT NOT NULL DEFAULT '[]',
                thoughts_json TEXT NOT NULL DEFAULT '[]',
                tool_calls_json TEXT NOT NULL DEFAULT '[]',
                plan_json TEXT NOT NULL DEFAULT '[]',
                context_items_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS screenshots (
                id TEXT PRIMARY KEY,
                chat_id TEXT,
                page_url TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                filename TEXT NOT NULL,
                path TEXT NOT NULL,
                url TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS approval_requests (
                id TEXT PRIMARY KEY,
                chat_id TEXT,
                source TEXT NOT NULL,
                action TEXT NOT NULL,
                summary TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                status TEXT NOT NULL,
                reason TEXT,
                created_at TEXT NOT NULL,
                resolved_at TEXT
            );

            CREATE TABLE IF NOT EXISTS acp_sessions (
                chat_id TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                cwd TEXT NOT NULL,
                session_id TEXT NOT NULL,
                sent_message_ids_json TEXT NOT NULL DEFAULT '[]',
                model TEXT NOT NULL DEFAULT '',
                last_context_size INTEGER,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (chat_id, agent_id, cwd)
            );

            CREATE TABLE IF NOT EXISTS change_guides (
                chat_id TEXT NOT NULL,
                scope TEXT NOT NULL,
                diff_fingerprint TEXT NOT NULL,
                source TEXT NOT NULL,
                guide_json TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (chat_id, scope, diff_fingerprint)
            );

            CREATE TABLE IF NOT EXISTS change_guide_reviewed (
                chat_id TEXT NOT NULL,
                diff_fingerprint TEXT NOT NULL,
                reviewed_files_json TEXT NOT NULL DEFAULT '[]',
                updated_at TEXT NOT NULL,
                PRIMARY KEY (chat_id, diff_fingerprint)
            );

            CREATE TABLE IF NOT EXISTS doc_comments (
                id TEXT PRIMARY KEY,
                chat_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                quote TEXT NOT NULL DEFAULT '',
                heading TEXT,
                block_index INTEGER,
                line_start INTEGER,
                line_end INTEGER,
                body TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'open',
                sent_message_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (chat_id) REFERENCES chats(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_chat_messages_chat_created
                ON chat_messages(chat_id, created_at);

            CREATE INDEX IF NOT EXISTS idx_acp_sessions_chat
                ON acp_sessions(chat_id);

            CREATE INDEX IF NOT EXISTS idx_doc_comments_chat_file
                ON doc_comments(chat_id, file_path, created_at);

            CREATE TABLE IF NOT EXISTS claude_desktop_handoffs (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                prompt TEXT NOT NULL DEFAULT '',
                ticket_code TEXT,
                ticket_url TEXT,
                project_id TEXT,
                source_chat_id TEXT,
                claude_chat_url TEXT,
                artifact_url TEXT,
                archived INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_claude_desktop_handoffs_archived_updated
                ON claude_desktop_handoffs(archived, updated_at DESC);
            ",
        )
        .map_err(|e| format!("init schema: {e}"))?;

        Self::ensure_column(&conn, "projects", "default_branch", "TEXT")?;
        Self::ensure_column(
            &conn,
            "projects",
            "default_use_worktree",
            "INTEGER NOT NULL DEFAULT 1",
        )?;
        Self::ensure_column(&conn, "chats", "title_locked", "INTEGER NOT NULL DEFAULT 0")?;
        Self::ensure_column(&conn, "chats", "topic_divergence_json", "TEXT")?;
        Self::ensure_column(&conn, "chats", "dismissed_divergence_message_id", "TEXT")?;
        Self::ensure_column(&conn, "chats", "work_overlap_json", "TEXT")?;
        Self::ensure_column(&conn, "chats", "dismissed_overlap_work_id", "TEXT")?;
        Self::ensure_column(&conn, "chats", "routing_suggestion_json", "TEXT")?;
        Self::ensure_column(&conn, "chats", "dismissed_routing_key", "TEXT")?;
        Self::ensure_column(&conn, "chats", "agent_id", "TEXT NOT NULL DEFAULT 'agy'")?;
        Self::ensure_column(&conn, "chats", "branch", "TEXT")?;
        Self::ensure_column(&conn, "chats", "worktree_path", "TEXT")?;
        Self::ensure_column(&conn, "chats", "handoff_from_chat_id", "TEXT")?;
        Self::ensure_column(&conn, "chats", "parent_chat_id", "TEXT")?;
        Self::ensure_column(&conn, "chats", "quoted_text", "TEXT")?;
        Self::ensure_column(&conn, "chats", "archived", "INTEGER NOT NULL DEFAULT 0")?;
        Self::ensure_column(&conn, "chats", "context_usage_json", "TEXT")?;
        Self::ensure_column(&conn, "chats", "created_by", "TEXT")?;
        Self::ensure_column(&conn, "chats", "inbox_state", "TEXT")?;
        Self::ensure_column(&conn, "chats", "inbox_badge", "TEXT")?;
        Self::ensure_column(&conn, "chats", "inbox_summary", "TEXT")?;
        Self::ensure_column(&conn, "chats", "inbox_draft_prompt", "TEXT")?;
        Self::ensure_column(&conn, "chats", "inbox_context_json", "TEXT")?;
        Self::ensure_column(
            &conn,
            "chat_messages",
            "thoughts_json",
            "TEXT NOT NULL DEFAULT '[]'",
        )?;
        Self::ensure_column(
            &conn,
            "chat_messages",
            "tool_calls_json",
            "TEXT NOT NULL DEFAULT '[]'",
        )?;
        Self::ensure_column(
            &conn,
            "chat_messages",
            "plan_json",
            "TEXT NOT NULL DEFAULT '[]'",
        )?;
        Self::ensure_column(
            &conn,
            "chat_messages",
            "context_items_json",
            "TEXT NOT NULL DEFAULT '[]'",
        )?;
        crate::team::db::init_team_tables(&conn)?;
        crate::work::init_work_tables(&conn)?;
        Ok(())
    }

    pub(crate) fn with_conn<T, F>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        f(&conn)
    }

    fn ensure_column(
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

    // ========================================================================
    // Chats
    // ========================================================================

    pub fn list_chats(&self) -> Result<Vec<Chat>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, title_locked, topic_divergence_json, model, agent_id, project_id, branch, worktree_path, handoff_from_chat_id, parent_chat_id, quoted_text, pinned, archived, context_usage_json, created_by, inbox_state, inbox_badge, inbox_summary, last_message_preview, last_message_at, created_at, updated_at, work_overlap_json, inbox_draft_prompt, inbox_context_json, routing_suggestion_json
                 FROM chats
                 ORDER BY pinned DESC, COALESCE(NULLIF(last_message_at, ''), updated_at) DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let divergence_json: Option<String> = r.get(3)?;
                let topic_divergence = divergence_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<TopicDivergenceSuggestion>(s).ok());
                let usage_json: Option<String> = r.get(14)?;
                let context_usage = usage_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<ContextWindowUsage>(s).ok());
                let overlap_json: Option<String> = r.get(23)?;
                let work_overlap = overlap_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<WorkOverlapSuggestion>(s).ok());
                let inbox_context_json: Option<String> = r.get(25)?;
                let inbox_context_items = inbox_context_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<Vec<AttachedContextItem>>(s).ok())
                    .unwrap_or_default();
                let routing_json: Option<String> = r.get(26)?;
                let routing_suggestion = routing_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<RoutingSuggestion>(s).ok());
                Ok(Chat {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    title_locked: r.get::<_, i64>(2).unwrap_or(0) != 0,
                    topic_divergence,
                    work_overlap,
                    routing_suggestion,
                    model: r.get(4)?,
                    agent_id: r.get::<_, String>(5).unwrap_or_else(|_| "agy".to_string()),
                    project_id: r.get(6)?,
                    branch: r.get(7)?,
                    worktree_path: r.get(8)?,
                    handoff_from_chat_id: r.get(9)?,
                    parent_chat_id: r.get(10)?,
                    quoted_text: r.get(11)?,
                    pinned: r.get::<_, i64>(12)? != 0,
                    archived: r.get::<_, i64>(13).unwrap_or(0) != 0,
                    context_usage,
                    created_by: r.get(15)?,
                    inbox_state: r.get(16)?,
                    inbox_badge: r.get(17)?,
                    inbox_summary: r.get(18)?,
                    inbox_draft_prompt: r.get(24)?,
                    inbox_context_items,
                    last_message_preview: r.get(19)?,
                    last_message_at: r.get(20)?,
                    created_at: r.get(21)?,
                    updated_at: r.get(22)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_chat(&self, id: &str) -> Result<Option<Chat>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, title, title_locked, topic_divergence_json, model, agent_id, project_id, branch, worktree_path, handoff_from_chat_id, parent_chat_id, quoted_text, pinned, archived, context_usage_json, created_by, inbox_state, inbox_badge, inbox_summary, last_message_preview, last_message_at, created_at, updated_at, work_overlap_json, inbox_draft_prompt, inbox_context_json, routing_suggestion_json
             FROM chats WHERE id = ?1",
            params![id],
            |r| {
                let divergence_json: Option<String> = r.get(3)?;
                let topic_divergence = divergence_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<TopicDivergenceSuggestion>(s).ok());
                let usage_json: Option<String> = r.get(14)?;
                let context_usage = usage_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<ContextWindowUsage>(s).ok());
                let overlap_json: Option<String> = r.get(23)?;
                let work_overlap = overlap_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<WorkOverlapSuggestion>(s).ok());
                let inbox_context_json: Option<String> = r.get(25)?;
                let inbox_context_items = inbox_context_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<Vec<AttachedContextItem>>(s).ok())
                    .unwrap_or_default();
                let routing_json: Option<String> = r.get(26)?;
                let routing_suggestion = routing_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<RoutingSuggestion>(s).ok());
                Ok(Chat {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    title_locked: r.get::<_, i64>(2).unwrap_or(0) != 0,
                    topic_divergence,
                    work_overlap,
                    routing_suggestion,
                    model: r.get(4)?,
                    agent_id: r.get::<_, String>(5).unwrap_or_else(|_| "agy".to_string()),
                    project_id: r.get(6)?,
                    branch: r.get(7)?,
                    worktree_path: r.get(8)?,
                    handoff_from_chat_id: r.get(9)?,
                    parent_chat_id: r.get(10)?,
                    quoted_text: r.get(11)?,
                    pinned: r.get::<_, i64>(12)? != 0,
                    archived: r.get::<_, i64>(13).unwrap_or(0) != 0,
                    context_usage,
                    created_by: r.get(15)?,
                    inbox_state: r.get(16)?,
                    inbox_badge: r.get(17)?,
                    inbox_summary: r.get(18)?,
                    inbox_draft_prompt: r.get(24)?,
                    inbox_context_items,
                    last_message_preview: r.get(19)?,
                    last_message_at: r.get(20)?,
                    created_at: r.get(21)?,
                    updated_at: r.get(22)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_chat(&self, req: CreateChatReq) -> Result<Chat, String> {
        let now = Utc::now().to_rfc3339();
        let id = format!("chat-{}", Uuid::new_v4());
        let title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("New Chat")
            .to_string();
        let model = req
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("neon")
            .to_string();
        let agent_id = req
            .agent_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("agy")
            .to_string();
        let project_id = req
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let branch = req
            .branch
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let worktree_path = req
            .worktree_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let handoff_from_chat_id = req
            .handoff_from_chat_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let parent_chat_id = req
            .parent_chat_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let quoted_text = req
            .quoted_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let created_by = req
            .created_by
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let inbox_state = normalize_and_validate_inbox_state(req.inbox_state.as_deref())?;
        let inbox_badge = normalize_inbox_badge(req.inbox_badge.as_deref());
        let inbox_summary = normalize_inbox_summary(req.inbox_summary.as_deref());
        let inbox_draft_prompt = normalize_inbox_draft_prompt(req.inbox_draft_prompt.as_deref());
        let inbox_context_items = normalize_inbox_context_items(req.inbox_context_items);
        let inbox_context_json = if inbox_context_items.is_empty() {
            None
        } else {
            serde_json::to_string(&inbox_context_items).ok()
        };

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO chats (id, title, model, agent_id, project_id, branch, worktree_path, handoff_from_chat_id, parent_chat_id, quoted_text, created_by, inbox_state, inbox_badge, inbox_summary, inbox_draft_prompt, inbox_context_json, pinned, archived, last_message_preview, last_message_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 0, 0, '', '', ?17, ?17)",
            params![
                id,
                title,
                model,
                agent_id,
                project_id,
                branch,
                worktree_path,
                handoff_from_chat_id,
                parent_chat_id,
                quoted_text,
                created_by,
                inbox_state,
                inbox_badge,
                inbox_summary,
                inbox_draft_prompt,
                inbox_context_json,
                now
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(Chat {
            id,
            title,
            title_locked: false,
            topic_divergence: None,
            work_overlap: None,
            routing_suggestion: None,
            model,
            agent_id,
            project_id,
            branch,
            worktree_path,
            handoff_from_chat_id,
            parent_chat_id,
            quoted_text,
            pinned: false,
            archived: false,
            context_usage: None,
            created_by,
            inbox_state,
            inbox_badge,
            inbox_summary,
            inbox_draft_prompt,
            inbox_context_items,
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn update_chat(&self, id: &str, req: UpdateChatReq) -> Result<Option<Chat>, String> {
        let Some(mut chat) = self.get_chat(id)? else {
            return Ok(None);
        };
        let mut only_dismiss = (req.dismiss_topic_divergence
            || req.dismiss_work_overlap
            || req.dismiss_routing_suggestion)
            && req.title.is_none()
            && req.title_locked.is_none()
            && req.model.is_none()
            && req.agent_id.is_none()
            && req.project_id.is_none()
            && req.branch.is_none()
            && req.worktree_path.is_none()
            && req.pinned.is_none()
            && req.archived.is_none()
            && req.inbox_state.is_none()
            && req.inbox_badge.is_none()
            && req.inbox_summary.is_none()
            && req.inbox_draft_prompt.is_none()
            && req.inbox_context_items.is_none();
        if let Some(title) = req.title {
            let t = title.trim();
            if !t.is_empty() {
                chat.title = t.to_string();
            }
        }
        if let Some(locked) = req.title_locked {
            chat.title_locked = locked;
        }
        let mut dismissed_msg_id: Option<String> = None;
        if req.dismiss_topic_divergence {
            dismissed_msg_id = chat
                .topic_divergence
                .as_ref()
                .map(|d| d.message_id.clone());
            chat.topic_divergence = None;
        }
        let mut dismissed_overlap_id: Option<String> = None;
        if req.dismiss_work_overlap {
            dismissed_overlap_id = chat
                .work_overlap
                .as_ref()
                .map(|o| o.work_item_id.clone());
            chat.work_overlap = None;
        }
        let mut dismissed_routing_key: Option<String> = None;
        if req.dismiss_routing_suggestion {
            dismissed_routing_key = chat
                .routing_suggestion
                .as_ref()
                .map(RoutingSuggestion::dedupe_key);
            chat.routing_suggestion = None;
        }
        let mut routing_cleared_by_switch = false;
        if let Some(model) = req.model {
            let m = model.trim();
            if !m.is_empty() {
                if m != chat.model {
                    routing_cleared_by_switch = true;
                }
                chat.model = m.to_string();
            }
        }
        if let Some(agent_id) = req.agent_id {
            let a = agent_id.trim();
            if !a.is_empty() {
                if a != chat.agent_id {
                    routing_cleared_by_switch = true;
                }
                chat.agent_id = a.to_string();
            }
        }
        if routing_cleared_by_switch {
            chat.routing_suggestion = None;
        }
        if let Some(pid) = req.project_id {
            let p = pid.trim();
            let next_pid = if p.is_empty() {
                None
            } else {
                Some(p.to_string())
            };
            if next_pid != chat.project_id {
                chat.project_id = next_pid;
                if req.branch.is_none() {
                    chat.branch = None;
                }
                if req.worktree_path.is_none() {
                    chat.worktree_path = None;
                }
            }
        }
        if let Some(branch) = req.branch {
            let b = branch.trim();
            chat.branch = if b.is_empty() {
                None
            } else {
                Some(b.to_string())
            };
        }
        if let Some(wt) = req.worktree_path {
            let w = wt.trim();
            chat.worktree_path = if w.is_empty() {
                None
            } else {
                Some(w.to_string())
            };
        }
        if let Some(pinned) = req.pinned {
            chat.pinned = pinned;
        }
        if let Some(archived) = req.archived {
            chat.archived = archived;
            if archived {
                chat.pinned = false;
            }
        }
        if let Some(next_inbox_state) = req.inbox_state {
            chat.inbox_state = normalize_and_validate_inbox_state(next_inbox_state.as_deref())?;
        }
        if let Some(next_inbox_badge) = req.inbox_badge {
            chat.inbox_badge = normalize_inbox_badge(next_inbox_badge.as_deref());
        }
        if let Some(next_inbox_summary) = req.inbox_summary {
            chat.inbox_summary = normalize_inbox_summary(next_inbox_summary.as_deref());
        }
        if let Some(next_inbox_draft_prompt) = req.inbox_draft_prompt {
            chat.inbox_draft_prompt =
                normalize_inbox_draft_prompt(next_inbox_draft_prompt.as_deref());
        }
        if let Some(next_inbox_context_items) = req.inbox_context_items {
            chat.inbox_context_items = normalize_inbox_context_items(next_inbox_context_items);
        }
        if !only_dismiss {
            chat.updated_at = Utc::now().to_rfc3339();
        } else {
            only_dismiss = true;
        }

        let divergence_json = chat
            .topic_divergence
            .as_ref()
            .and_then(|d| serde_json::to_string(d).ok());
        let overlap_json = chat
            .work_overlap
            .as_ref()
            .and_then(|o| serde_json::to_string(o).ok());
        let inbox_context_json = if chat.inbox_context_items.is_empty() {
            None
        } else {
            serde_json::to_string(&chat.inbox_context_items).ok()
        };

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            if let Some(ref dismissed_id) = dismissed_msg_id {
                conn.execute(
                    "UPDATE chats SET title = ?1, title_locked = ?2, topic_divergence_json = ?3, dismissed_divergence_message_id = ?4, work_overlap_json = ?5, model = ?6, agent_id = ?7, project_id = ?8, branch = ?9, worktree_path = ?10, pinned = ?11, archived = ?12, inbox_state = ?13, inbox_badge = ?14, inbox_summary = ?15, inbox_draft_prompt = ?16, inbox_context_json = ?17, updated_at = ?18 WHERE id = ?19",
                    params![
                        chat.title,
                        if chat.title_locked { 1 } else { 0 },
                        divergence_json,
                        dismissed_id,
                        overlap_json,
                        chat.model,
                        chat.agent_id,
                        chat.project_id,
                        chat.branch,
                        chat.worktree_path,
                        if chat.pinned { 1 } else { 0 },
                        if chat.archived { 1 } else { 0 },
                        chat.inbox_state,
                        chat.inbox_badge,
                        chat.inbox_summary,
                        chat.inbox_draft_prompt,
                        inbox_context_json,
                        chat.updated_at,
                        chat.id
                    ],
                )
                .map_err(|e| e.to_string())?;
            } else {
                let _ = only_dismiss;
                conn.execute(
                    "UPDATE chats SET title = ?1, title_locked = ?2, topic_divergence_json = ?3, work_overlap_json = ?4, model = ?5, agent_id = ?6, project_id = ?7, branch = ?8, worktree_path = ?9, pinned = ?10, archived = ?11, inbox_state = ?12, inbox_badge = ?13, inbox_summary = ?14, inbox_draft_prompt = ?15, inbox_context_json = ?16, updated_at = ?17 WHERE id = ?18",
                    params![
                        chat.title,
                        if chat.title_locked { 1 } else { 0 },
                        divergence_json,
                        overlap_json,
                        chat.model,
                        chat.agent_id,
                        chat.project_id,
                        chat.branch,
                        chat.worktree_path,
                        if chat.pinned { 1 } else { 0 },
                        if chat.archived { 1 } else { 0 },
                        chat.inbox_state,
                        chat.inbox_badge,
                        chat.inbox_summary,
                        chat.inbox_draft_prompt,
                        inbox_context_json,
                        chat.updated_at,
                        chat.id
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(ref dismissed_work_id) = dismissed_overlap_id {
                let _ = conn.execute(
                    "UPDATE chats SET dismissed_overlap_work_id = ?1 WHERE id = ?2",
                    params![dismissed_work_id, chat.id],
                );
            }
            if req.dismiss_routing_suggestion || routing_cleared_by_switch {
                let routing_json = chat
                    .routing_suggestion
                    .as_ref()
                    .and_then(|r| serde_json::to_string(r).ok());
                if let Some(ref key) = dismissed_routing_key {
                    let _ = conn.execute(
                        "UPDATE chats SET routing_suggestion_json = ?1, dismissed_routing_key = ?2 WHERE id = ?3",
                        params![routing_json, key, chat.id],
                    );
                } else {
                    let _ = conn.execute(
                        "UPDATE chats SET routing_suggestion_json = ?1 WHERE id = ?2",
                        params![routing_json, chat.id],
                    );
                }
            }
        }
        if req.archived == Some(true) {
            let _ = crate::work::mark_work_item_done_for_chat(self, &chat.id);
        }
        Ok(Some(chat))
    }

    /// Atomically applies background auto-title and/or topic-divergence evaluation results.
    /// Respects `title_locked` (never overwrites user-renamed titles), avoids re-raising
    /// a divergence suggestion that the user already dismissed for the same `message_id`,
    /// and preserves `updated_at`/`last_message_at` so sidebar ordering stays stable.
    /// Returns `Ok(Some(chat))` only when at least one field actually changed.
    pub fn apply_chat_evaluation(
        &self,
        id: &str,
        auto_title: Option<&str>,
        divergence: Option<TopicDivergenceSuggestion>,
    ) -> Result<Option<Chat>, String> {
        let mut changed = false;
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let row: Option<(String, i64, Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT title, title_locked, topic_divergence_json, dismissed_divergence_message_id FROM chats WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get::<_, i64>(1).unwrap_or(0), r.get(2)?, r.get(3)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some((current_title, title_locked_int, current_div_json, dismissed_msg_id)) = row
            else {
                return Ok(None);
            };
            let title_locked = title_locked_int != 0;
            let current_div = current_div_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<TopicDivergenceSuggestion>(s).ok());

            let next_title = match auto_title.map(str::trim).filter(|s| !s.is_empty()) {
                Some(t) if !title_locked && t != current_title => {
                    changed = true;
                    t.to_string()
                }
                _ => current_title,
            };

            let next_div = match divergence {
                Some(div)
                    if dismissed_msg_id.as_deref() != Some(div.message_id.as_str()) =>
                {
                    let same_as_current = current_div.as_ref().is_some_and(|cur| {
                        cur.message_id == div.message_id
                            && cur.suggested_title == div.suggested_title
                            && cur.reason == div.reason
                    });
                    if !same_as_current {
                        changed = true;
                        Some(div)
                    } else {
                        current_div
                    }
                }
                _ => current_div,
            };

            if changed {
                let next_div_json = next_div
                    .as_ref()
                    .and_then(|d| serde_json::to_string(d).ok());
                conn.execute(
                    "UPDATE chats SET title = ?1, topic_divergence_json = ?2 WHERE id = ?3",
                    params![next_title, next_div_json, id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        if changed {
            self.get_chat(id)
        } else {
            Ok(None)
        }
    }

    pub fn set_chat_work_overlap(
        &self,
        id: &str,
        overlap: Option<WorkOverlapSuggestion>,
    ) -> Result<Option<Chat>, String> {
        let mut changed = false;
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let row: Option<(Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT work_overlap_json, dismissed_overlap_work_id FROM chats WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some((current_json, dismissed_work_id)) = row else {
                return Ok(None);
            };
            let current = current_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<WorkOverlapSuggestion>(s).ok());
            let next = match overlap {
                Some(ov) if dismissed_work_id.as_deref() != Some(ov.work_item_id.as_str()) => {
                    let same = current.as_ref().is_some_and(|c| {
                        c.work_item_id == ov.work_item_id && c.reason == ov.reason
                    });
                    if !same {
                        changed = true;
                        Some(ov)
                    } else {
                        current
                    }
                }
                _ => current,
            };
            if changed {
                let next_json = next.as_ref().and_then(|o| serde_json::to_string(o).ok());
                conn.execute(
                    "UPDATE chats SET work_overlap_json = ?1 WHERE id = ?2",
                    params![next_json, id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        if changed {
            self.get_chat(id)
        } else {
            Ok(None)
        }
    }

    pub fn set_chat_routing_suggestion(
        &self,
        id: &str,
        suggestion: Option<RoutingSuggestion>,
    ) -> Result<Option<Chat>, String> {
        let mut changed = false;
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let row: Option<(Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT routing_suggestion_json, dismissed_routing_key FROM chats WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some((current_json, dismissed_key)) = row else {
                return Ok(None);
            };
            let current = current_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<RoutingSuggestion>(s).ok());
            let next = match suggestion {
                Some(rs) if dismissed_key.as_deref() != Some(rs.dedupe_key().as_str()) => {
                    let same = current.as_ref().is_some_and(|c| {
                        c.dedupe_key() == rs.dedupe_key() && c.reason == rs.reason
                    });
                    if !same {
                        changed = true;
                        Some(rs)
                    } else {
                        current
                    }
                }
                _ => current,
            };
            if changed {
                let next_json = next.as_ref().and_then(|r| serde_json::to_string(r).ok());
                conn.execute(
                    "UPDATE chats SET routing_suggestion_json = ?1 WHERE id = ?2",
                    params![next_json, id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        if changed {
            self.get_chat(id)
        } else {
            Ok(None)
        }
    }

    pub fn delete_chat(&self, id: &str) -> Result<bool, String> {
        let _ = crate::work::mark_work_item_done_for_chat(self, id);
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let _ = conn.execute("DELETE FROM acp_sessions WHERE chat_id = ?1", params![id]);
        let affected = conn
            .execute("DELETE FROM chats WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(affected > 0)
    }

    // ========================================================================
    // Persisted ACP Sessions
    // ========================================================================

    pub fn get_acp_session(
        &self,
        chat_id: &str,
        agent_id: &str,
        cwd: &str,
    ) -> Result<Option<PersistedAcpSession>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT chat_id, agent_id, cwd, session_id, sent_message_ids_json, model, last_context_size
             FROM acp_sessions
             WHERE chat_id = ?1 AND agent_id = ?2 AND cwd = ?3",
            params![chat_id, agent_id, cwd],
            |r| {
                let sent_json: String = r.get(4)?;
                let last_ctx: Option<i64> = r.get(6)?;
                Ok(PersistedAcpSession {
                    chat_id: r.get(0)?,
                    agent_id: r.get(1)?,
                    cwd: r.get(2)?,
                    session_id: r.get(3)?,
                    sent_message_ids: serde_json::from_str(&sent_json).unwrap_or_default(),
                    model: r.get(5)?,
                    last_context_size: last_ctx.and_then(|v| u64::try_from(v).ok()),
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn upsert_acp_session(&self, session: &PersistedAcpSession) -> Result<(), String> {
        let sent_json =
            serde_json::to_string(&session.sent_message_ids).map_err(|e| e.to_string())?;
        let last_ctx = session
            .last_context_size
            .and_then(|v| i64::try_from(v).ok());
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO acp_sessions (
                chat_id, agent_id, cwd, session_id, sent_message_ids_json, model, last_context_size, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(chat_id, agent_id, cwd) DO UPDATE SET
                session_id = excluded.session_id,
                sent_message_ids_json = excluded.sent_message_ids_json,
                model = excluded.model,
                last_context_size = excluded.last_context_size,
                updated_at = excluded.updated_at",
            params![
                session.chat_id,
                session.agent_id,
                session.cwd,
                session.session_id,
                sent_json,
                session.model,
                last_ctx,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_acp_session(
        &self,
        chat_id: &str,
        agent_id: &str,
        cwd: &str,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let affected = conn
            .execute(
                "DELETE FROM acp_sessions WHERE chat_id = ?1 AND agent_id = ?2 AND cwd = ?3",
                params![chat_id, agent_id, cwd],
            )
            .map_err(|e| e.to_string())?;
        Ok(affected > 0)
    }

    pub fn delete_acp_sessions_for_chat(&self, chat_id: &str) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let affected = conn
            .execute("DELETE FROM acp_sessions WHERE chat_id = ?1", params![chat_id])
            .map_err(|e| e.to_string())?;
        Ok(affected)
    }

    pub fn touch_chat_preview(
        &self,
        chat_id: &str,
        content: &str,
        attachments: &[Attachment],
    ) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let preview = preview_from_content(content, attachments);
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE chats SET last_message_preview = ?1, last_message_at = ?2, updated_at = ?2 WHERE id = ?3",
            params![preview, now, chat_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_chat_context_usage(
        &self,
        chat_id: &str,
        usage: Option<&ContextWindowUsage>,
    ) -> Result<(), String> {
        let usage_json = match usage {
            Some(u) => Some(serde_json::to_string(u).map_err(|e| e.to_string())?),
            None => None,
        };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE chats SET context_usage_json = ?1 WHERE id = ?2",
            params![usage_json, chat_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ========================================================================
    // Chat Messages
    // ========================================================================

    pub fn list_messages(&self, chat_id: &str) -> Result<Vec<ChatMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, chat_id, role, content, model, attachments_json, thoughts_json, tool_calls_json, plan_json, context_items_json, created_at
                 FROM chat_messages
                 WHERE chat_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![chat_id], |r| {
                let att_json: String = r.get(5)?;
                let thoughts_json: String = r.get(6)?;
                let tools_json: String = r.get(7)?;
                let plan_json: String = r.get(8)?;
                let ctx_json: String = r.get(9)?;
                Ok(ChatMessage {
                    id: r.get(0)?,
                    chat_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    model: r.get(4)?,
                    attachments: serde_json::from_str(&att_json).unwrap_or_default(),
                    thoughts: serde_json::from_str(&thoughts_json).unwrap_or_default(),
                    tool_calls: serde_json::from_str(&tools_json).unwrap_or_default(),
                    plan: serde_json::from_str(&plan_json).unwrap_or_default(),
                    context_items: serde_json::from_str(&ctx_json).unwrap_or_default(),
                    created_at: r.get(10)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_message(&self, id: &str) -> Result<Option<ChatMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, chat_id, role, content, model, attachments_json, thoughts_json, tool_calls_json, plan_json, context_items_json, created_at
             FROM chat_messages WHERE id = ?1",
            params![id],
            |r| {
                let att_json: String = r.get(5)?;
                let thoughts_json: String = r.get(6)?;
                let tools_json: String = r.get(7)?;
                let plan_json: String = r.get(8)?;
                let ctx_json: String = r.get(9)?;
                Ok(ChatMessage {
                    id: r.get(0)?,
                    chat_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    model: r.get(4)?,
                    attachments: serde_json::from_str(&att_json).unwrap_or_default(),
                    thoughts: serde_json::from_str(&thoughts_json).unwrap_or_default(),
                    tool_calls: serde_json::from_str(&tools_json).unwrap_or_default(),
                    plan: serde_json::from_str(&plan_json).unwrap_or_default(),
                    context_items: serde_json::from_str(&ctx_json).unwrap_or_default(),
                    created_at: r.get(10)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    /// Return assistant tool calls that mention a `git ... push` command for non-archived chats.
    pub fn list_chat_git_push_tool_calls(
        &self,
    ) -> Result<std::collections::HashMap<String, Vec<ToolCallRecord>>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT m.chat_id, m.tool_calls_json
                 FROM chat_messages m
                 INNER JOIN chats c ON c.id = m.chat_id
                 WHERE c.archived = 0
                   AND m.role = 'assistant'
                   AND m.tool_calls_json LIKE '%git %push%'",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;

        let mut by_chat: std::collections::HashMap<String, Vec<ToolCallRecord>> =
            std::collections::HashMap::new();
        for row in rows {
            let (chat_id, tools_json) = row.map_err(|e| e.to_string())?;
            let calls: Vec<ToolCallRecord> = serde_json::from_str(&tools_json).unwrap_or_default();
            if !calls.is_empty() {
                by_chat.entry(chat_id).or_default().extend(calls);
            }
        }
        Ok(by_chat)
    }

    #[cfg(test)]
    pub fn create_message(
        &self,
        chat_id: &str,
        role: &str,
        content: &str,
        model: Option<&str>,
        attachments: Vec<Attachment>,
    ) -> Result<ChatMessage, String> {
        self.create_message_full(
            chat_id,
            role,
            content,
            model,
            attachments,
            vec![],
            vec![],
            vec![],
            vec![],
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_message_full(
        &self,
        chat_id: &str,
        role: &str,
        content: &str,
        model: Option<&str>,
        attachments: Vec<Attachment>,
        thoughts: Vec<String>,
        tool_calls: Vec<ToolCallRecord>,
        plan: Vec<PlanEntry>,
        context_items: Vec<AttachedContextItem>,
    ) -> Result<ChatMessage, String> {
        let id = format!("msg-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let att_json = serde_json::to_string(&attachments).map_err(|e| e.to_string())?;
        let thoughts_json = serde_json::to_string(&thoughts).map_err(|e| e.to_string())?;
        let tools_json = serde_json::to_string(&tool_calls).map_err(|e| e.to_string())?;
        let plan_json = serde_json::to_string(&plan).map_err(|e| e.to_string())?;
        let ctx_json = serde_json::to_string(&context_items).map_err(|e| e.to_string())?;
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO chat_messages (id, chat_id, role, content, model, attachments_json, thoughts_json, tool_calls_json, plan_json, context_items_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![id, chat_id, role, content, model, att_json, thoughts_json, tools_json, plan_json, ctx_json, now],
            )
            .map_err(|e| e.to_string())?;
        }
        self.touch_chat_preview(chat_id, content, &attachments)?;
        Ok(ChatMessage {
            id,
            chat_id: chat_id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            model: model.map(str::to_string),
            attachments,
            thoughts,
            tool_calls,
            plan,
            context_items,
            created_at: now,
        })
    }

    pub fn update_message(&self, id: &str, content: &str) -> Result<Option<ChatMessage>, String> {
        let Some(mut msg) = self.get_message(id)? else {
            return Ok(None);
        };
        msg.content = content.to_string();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE chat_messages SET content = ?1 WHERE id = ?2",
            params![msg.content, msg.id],
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(msg))
    }

    pub fn delete_message(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let affected = conn
            .execute("DELETE FROM chat_messages WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(affected > 0)
    }

    pub fn clear_chat_messages(&self, chat_id: &str) -> Result<(), String> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM chat_messages WHERE chat_id = ?1",
            params![chat_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE chats SET last_message_preview = '', last_message_at = '', context_usage_json = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, chat_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_last_assistant_message(&self, chat_id: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let last: Option<(String, String)> = conn
            .query_row(
                "SELECT id, role FROM chat_messages WHERE chat_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                params![chat_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((msg_id, role)) = last {
            if role == "assistant" {
                conn.execute("DELETE FROM chat_messages WHERE id = ?1", params![msg_id])
                    .map_err(|e| e.to_string())?;
                return Ok(Some(msg_id));
            }
        }
        Ok(None)
    }

    // ========================================================================
    // Projects (Local Repo Folders)
    // ========================================================================

    pub fn list_projects(&self) -> Result<Vec<Project>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, path, color, default_branch, default_use_worktree, created_at, updated_at
                 FROM projects ORDER BY name COLLATE NOCASE ASC",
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
                    default_branch: r.get(5)?,
                    default_use_worktree: r.get::<_, i64>(6).unwrap_or(0) != 0,
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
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
            "SELECT id, name, description, path, color, default_branch, default_use_worktree, created_at, updated_at
             FROM projects WHERE id = ?1",
            params![id],
            |r| {
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    path: r.get(3)?,
                    color: r.get(4)?,
                    default_branch: r.get(5)?,
                    default_use_worktree: r.get::<_, i64>(6).unwrap_or(0) != 0,
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_project(&self, req: CreateProjectReq) -> Result<Project, String> {
        let name = req.name.trim();
        if name.is_empty() {
            return Err("Project name is required".to_string());
        }
        let id = format!("proj-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let path = req.path.unwrap_or_default().trim().to_string();
        let color = if req.color.trim().is_empty() {
            "#1884fc".to_string()
        } else {
            req.color.trim().to_string()
        };
        let description = req.description.trim().to_string();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO projects (id, name, description, path, color, default_branch, default_use_worktree, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, 1, ?6, ?6)",
            params![id, name, description, path, color, now],
        )
        .map_err(|e| e.to_string())?;

        Ok(Project {
            id,
            name: name.to_string(),
            description,
            path,
            color,
            default_branch: None,
            default_use_worktree: true,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn update_project(&self, id: &str, req: UpdateProjectReq) -> Result<Option<Project>, String> {
        let Some(mut proj) = self.get_project(id)? else {
            return Ok(None);
        };
        if let Some(name) = req.name {
            let n = name.trim();
            if !n.is_empty() {
                proj.name = n.to_string();
            }
        }
        if let Some(desc) = req.description {
            proj.description = desc.trim().to_string();
        }
        if let Some(path) = req.path {
            proj.path = path.trim().to_string();
        }
        if let Some(color) = req.color {
            let c = color.trim();
            if !c.is_empty() {
                proj.color = c.to_string();
            }
        }
        if let Some(default_branch) = req.default_branch {
            let b = default_branch.trim();
            proj.default_branch = if b.is_empty() {
                None
            } else {
                Some(b.to_string())
            };
        }
        if let Some(default_use_worktree) = req.default_use_worktree {
            proj.default_use_worktree = default_use_worktree;
        }
        proj.updated_at = Utc::now().to_rfc3339();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE projects SET name = ?1, description = ?2, path = ?3, color = ?4, default_branch = ?5, default_use_worktree = ?6, updated_at = ?7 WHERE id = ?8",
            params![
                proj.name,
                proj.description,
                proj.path,
                proj.color,
                proj.default_branch,
                if proj.default_use_worktree { 1 } else { 0 },
                proj.updated_at,
                proj.id
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(proj))
    }

    pub fn delete_project(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE chats SET project_id = NULL WHERE project_id = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        let affected = conn
            .execute("DELETE FROM projects WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(affected > 0)
    }

    // ========================================================================
    // Settings
    // ========================================================================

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
        settings.acp_permission_mode =
            normalize_acp_permission_mode(&settings.acp_permission_mode);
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

    pub fn get_cached_claude_usage(
        &self,
    ) -> Result<Option<crate::models::AntigravityUsageResponse>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let val: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'claude_acp_usage'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match val {
            Some(s) => Ok(serde_json::from_str(&s).ok()),
            None => Ok(None),
        }
    }

    pub fn save_cached_claude_usage(
        &self,
        usage: &crate::models::AntigravityUsageResponse,
    ) -> Result<(), String> {
        let json = serde_json::to_string(usage).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('claude_acp_usage', ?1)",
            params![json],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn patch_settings(&self, req: PatchSettingsReq) -> Result<AppSettings, String> {
        let mut s = self.get_settings()?;
        if let Some(v) = req.user_name {
            s.user_name = v.trim().to_string();
        }
        if let Some(v) = req.theme {
            s.theme = v;
        }
        if let Some(v) = req.accent {
            s.accent = v;
        }
        if let Some(v) = req.send_with_cmd_enter {
            s.send_with_cmd_enter = v;
        }
        if let Some(v) = req.execution_mode {
            s.execution_mode = v;
        }
        if let Some(v) = req.antigravity_cli_path {
            s.antigravity_cli_path = v.trim().to_string();
        }
        if let Some(v) = req.antigravity_model {
            s.antigravity_model = v.trim().to_string();
        }
        if let Some(v) = req.antigravity_agent {
            s.antigravity_agent = v.trim().to_string();
        }
        if let Some(v) = req.antigravity_minimal_customizations {
            s.antigravity_minimal_customizations = v;
        }
        if let Some(v) = req.antigravity_working_dir {
            s.antigravity_working_dir = v.trim().to_string();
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
        if let Some(v) = req.acp_permission_mode {
            s.acp_permission_mode = normalize_acp_permission_mode(&v);
        }
        if let Some(v) = req.claude_minimal_mode {
            s.claude_minimal_mode = v;
        }
        if let Some(v) = req.linear_api_key {
            s.linear_api_key = v.trim().to_string();
        }
        if let Some(v) = req.slack_bot_token {
            s.slack_bot_token = v.trim().to_string();
        }
        if let Some(v) = req.orchestration_main_agent {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                s.orchestration_main_agent = trimmed.to_string();
            }
        }
        if let Some(v) = req.orchestration_main_model {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                s.orchestration_main_model = trimmed.to_string();
            }
        }
        if let Some(v) = req.orchestration_sub_agent {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                s.orchestration_sub_agent = trimmed.to_string();
            }
        }
        if let Some(v) = req.orchestration_sub_model {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                s.orchestration_sub_model = trimmed.to_string();
            }
        }
        self.save_settings(&s)?;
        Ok(s)
    }

    // ========================================================================
    // Browser Screenshots & Approval Audit Log
    // ========================================================================

    pub fn save_screenshot(&self, s: &BrowserScreenshot) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO screenshots (id, chat_id, page_url, title, filename, path, url, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![s.id, s.chat_id, s.page_url, s.title, s.filename, s.path, s.url, s.created_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_screenshots(&self, chat_id: Option<&str>) -> Result<Vec<BrowserScreenshot>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        if let Some(cid) = chat_id.filter(|s| !s.trim().is_empty()) {
            let mut stmt = conn
                .prepare(
                    "SELECT id, chat_id, page_url, title, filename, path, url, created_at
                     FROM screenshots WHERE chat_id = ?1 ORDER BY created_at DESC LIMIT 50",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cid], |r| {
                    Ok(BrowserScreenshot {
                        id: r.get(0)?,
                        chat_id: r.get(1)?,
                        page_url: r.get(2)?,
                        title: r.get(3)?,
                        filename: r.get(4)?,
                        path: r.get(5)?,
                        url: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for row in rows {
                out.push(row.map_err(|e| e.to_string())?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT id, chat_id, page_url, title, filename, path, url, created_at
                     FROM screenshots ORDER BY created_at DESC LIMIT 50",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(BrowserScreenshot {
                        id: r.get(0)?,
                        chat_id: r.get(1)?,
                        page_url: r.get(2)?,
                        title: r.get(3)?,
                        filename: r.get(4)?,
                        path: r.get(5)?,
                        url: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for row in rows {
                out.push(row.map_err(|e| e.to_string())?);
            }
        }
        Ok(out)
    }

    pub fn upsert_approval_record(&self, rec: &ApprovalRequestRecord) -> Result<(), String> {
        let payload_json = serde_json::to_string(&rec.payload).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO approval_requests (id, chat_id, source, action, summary, payload_json, status, reason, created_at, resolved_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                rec.id,
                rec.chat_id,
                rec.source,
                rec.action,
                rec.summary,
                payload_json,
                rec.status,
                rec.reason,
                rec.created_at,
                rec.resolved_at
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_approval_records(&self, limit: usize) -> Result<Vec<ApprovalRequestRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, chat_id, source, action, summary, payload_json, status, reason, created_at, resolved_at
                 FROM approval_requests ORDER BY created_at DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                let payload_str: String = r.get(5)?;
                Ok(ApprovalRequestRecord {
                    id: r.get(0)?,
                    chat_id: r.get(1)?,
                    source: r.get(2)?,
                    action: r.get(3)?,
                    summary: r.get(4)?,
                    payload: serde_json::from_str(&payload_str).unwrap_or(serde_json::Value::Null),
                    status: r.get(6)?,
                    reason: r.get(7)?,
                    created_at: r.get(8)?,
                    resolved_at: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    // ========================================================================
    // Search
    // ========================================================================

    pub fn search(&self, raw_query: &str) -> Result<SearchResults, String> {
        let q = raw_query.trim();
        if q.is_empty() {
            return Ok(SearchResults {
                chats: vec![],
                messages: vec![],
            });
        }
        let pattern = format!("%{}%", escape_like(q));
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        let mut chat_stmt = conn
            .prepare(
                "SELECT id, title, project_id, last_message_preview, updated_at
                 FROM chats
                 WHERE title LIKE ?1 ESCAPE '\\' OR last_message_preview LIKE ?1 ESCAPE '\\'
                 ORDER BY updated_at DESC
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let chats = chat_stmt
            .query_map(params![pattern], |r| {
                Ok(SearchChatHit {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    project_id: r.get(2)?,
                    last_message_preview: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut msg_stmt = conn
            .prepare(
                "SELECT m.id, m.chat_id, c.title, m.role, m.content, m.created_at
                 FROM chat_messages m
                 JOIN chats c ON c.id = m.chat_id
                 WHERE m.content LIKE ?1 ESCAPE '\\'
                 ORDER BY m.created_at DESC
                 LIMIT 40",
            )
            .map_err(|e| e.to_string())?;
        let messages = msg_stmt
            .query_map(params![pattern], |r| {
                let content: String = r.get(4)?;
                Ok(SearchMessageHit {
                    id: r.get(0)?,
                    chat_id: r.get(1)?,
                    chat_title: r.get(2)?,
                    role: r.get(3)?,
                    snippet: extract_snippet(&content, q, 140),
                    created_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        Ok(SearchResults { chats, messages })
    }

    // ========================================================================
    // Change Guides Cache & Reviewed Files Persistence
    // ========================================================================

    pub fn get_cached_change_guide(
        &self,
        chat_id: &str,
        scope: &str,
        diff_fingerprint: &str,
    ) -> Result<Option<ChangeGuideResponse>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT guide_json FROM change_guides
                 WHERE chat_id = ?1 AND scope = ?2 AND diff_fingerprint = ?3",
                params![chat_id, scope, diff_fingerprint],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match raw {
            Some(json_str) => serde_json::from_str::<ChangeGuideResponse>(&json_str)
                .map(Some)
                .map_err(|e| format!("decode cached change guide: {e}")),
            None => Ok(None),
        }
    }

    pub fn upsert_cached_change_guide(
        &self,
        chat_id: &str,
        scope: &str,
        diff_fingerprint: &str,
        guide: &ChangeGuideResponse,
    ) -> Result<(), String> {
        let mut to_store = guide.clone();
        // Avoid storing duplicate raw_diff blobs in SQLite; hydrated from live git diff on read.
        to_store.raw_diff = String::new();
        let guide_json = serde_json::to_string(&to_store).map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO change_guides (chat_id, scope, diff_fingerprint, source, guide_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(chat_id, scope, diff_fingerprint) DO UPDATE SET
                source = excluded.source,
                guide_json = excluded.guide_json,
                updated_at = excluded.updated_at",
            params![chat_id, scope, diff_fingerprint, guide.source, guide_json, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_change_guide_reviewed(
        &self,
        chat_id: &str,
        diff_fingerprint: &str,
    ) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT reviewed_files_json FROM change_guide_reviewed
                 WHERE chat_id = ?1 AND diff_fingerprint = ?2",
                params![chat_id, diff_fingerprint],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match raw {
            Some(s) => Ok(serde_json::from_str::<Vec<String>>(&s).unwrap_or_default()),
            None => Ok(vec![]),
        }
    }

    pub fn upsert_change_guide_reviewed(
        &self,
        chat_id: &str,
        diff_fingerprint: &str,
        reviewed_files: &[String],
    ) -> Result<(), String> {
        // Deduplicate while preserving order
        let mut deduped: Vec<String> = Vec::with_capacity(reviewed_files.len());
        for f in reviewed_files {
            let trimmed = f.trim();
            if !trimmed.is_empty() && !deduped.iter().any(|existing| existing == trimmed) {
                deduped.push(trimmed.to_string());
            }
        }
        let json_str = serde_json::to_string(&deduped).map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO change_guide_reviewed (chat_id, diff_fingerprint, reviewed_files_json, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(chat_id, diff_fingerprint) DO UPDATE SET
                reviewed_files_json = excluded.reviewed_files_json,
                updated_at = excluded.updated_at",
            params![chat_id, diff_fingerprint, json_str, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ========================================================================
    // Inline Document Comments
    // ========================================================================

    pub fn is_valid_doc_comment_status(status: &str) -> bool {
        matches!(status, "open" | "sent" | "resolved")
    }

    pub fn validate_doc_comment_ranges(
        block_index: Option<i64>,
        line_start: Option<i64>,
        line_end: Option<i64>,
    ) -> Result<(), String> {
        if let Some(bi) = block_index {
            if bi < 0 {
                return Err("block_index cannot be negative".to_string());
            }
        }
        if let Some(ls) = line_start {
            if ls < 0 {
                return Err("line_start cannot be negative".to_string());
            }
        }
        if let Some(le) = line_end {
            if le < 0 {
                return Err("line_end cannot be negative".to_string());
            }
        }
        if let (Some(ls), Some(le)) = (line_start, line_end) {
            if le < ls {
                return Err("line_end cannot be less than line_start".to_string());
            }
        }
        Ok(())
    }

    fn map_doc_comment_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DocComment> {
        Ok(DocComment {
            id: r.get(0)?,
            chat_id: r.get(1)?,
            file_path: r.get(2)?,
            quote: r.get(3)?,
            heading: r.get(4)?,
            block_index: r.get(5)?,
            line_start: r.get(6)?,
            line_end: r.get(7)?,
            body: r.get(8)?,
            status: r.get(9)?,
            sent_message_id: r.get(10)?,
            created_at: r.get(11)?,
            updated_at: r.get(12)?,
        })
    }

    pub fn list_doc_comments(
        &self,
        chat_id: &str,
        file_path: Option<&str>,
    ) -> Result<Vec<DocComment>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let filter_path = file_path.map(str::trim).filter(|s| !s.is_empty());
        let mut out = Vec::new();
        if let Some(fp) = filter_path {
            let mut stmt = conn
                .prepare(
                    "SELECT id, chat_id, file_path, quote, heading, block_index, line_start, line_end, body, status, sent_message_id, created_at, updated_at
                     FROM doc_comments
                     WHERE chat_id = ?1 AND file_path = ?2
                     ORDER BY created_at ASC, rowid ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![chat_id, fp], Self::map_doc_comment_row)
                .map_err(|e| e.to_string())?;
            for row in rows {
                out.push(row.map_err(|e| e.to_string())?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT id, chat_id, file_path, quote, heading, block_index, line_start, line_end, body, status, sent_message_id, created_at, updated_at
                     FROM doc_comments
                     WHERE chat_id = ?1
                     ORDER BY created_at ASC, rowid ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![chat_id], Self::map_doc_comment_row)
                .map_err(|e| e.to_string())?;
            for row in rows {
                out.push(row.map_err(|e| e.to_string())?);
            }
        }
        Ok(out)
    }

    pub fn create_doc_comment(
        &self,
        chat_id: &str,
        req: CreateDocCommentReq,
    ) -> Result<DocComment, String> {
        let file_path = req.file_path.trim().to_string();
        if file_path.is_empty() {
            return Err("file_path cannot be empty".to_string());
        }
        let body = req.body.trim().to_string();
        if body.is_empty() {
            return Err("body cannot be empty".to_string());
        }
        Self::validate_doc_comment_ranges(req.block_index, req.line_start, req.line_end)?;
        let heading = req
            .heading
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let id = format!("dcmt-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let status = "open".to_string();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO doc_comments (
                id, chat_id, file_path, quote, heading, block_index, line_start, line_end,
                body, status, sent_message_id, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11, ?11)",
            params![
                id,
                chat_id,
                file_path,
                req.quote,
                heading,
                req.block_index,
                req.line_start,
                req.line_end,
                body,
                status,
                now
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(DocComment {
            id,
            chat_id: chat_id.to_string(),
            file_path,
            quote: req.quote,
            heading,
            block_index: req.block_index,
            line_start: req.line_start,
            line_end: req.line_end,
            body,
            status,
            sent_message_id: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn get_doc_comment(&self, id: &str) -> Result<Option<DocComment>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, chat_id, file_path, quote, heading, block_index, line_start, line_end, body, status, sent_message_id, created_at, updated_at
             FROM doc_comments WHERE id = ?1",
            params![id],
            Self::map_doc_comment_row,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn update_doc_comment(
        &self,
        id: &str,
        req: UpdateDocCommentReq,
    ) -> Result<Option<DocComment>, String> {
        let Some(mut comment) = self.get_doc_comment(id)? else {
            return Ok(None);
        };
        if let Some(body) = req.body {
            let trimmed = body.trim();
            if trimmed.is_empty() {
                return Err("body cannot be empty".to_string());
            }
            comment.body = trimmed.to_string();
        }
        if let Some(status) = req.status {
            let trimmed = status.trim();
            if !Self::is_valid_doc_comment_status(trimmed) {
                return Err(format!(
                    "Invalid status '{trimmed}': expected one of open, sent, resolved"
                ));
            }
            comment.status = trimmed.to_string();
        }
        if let Some(quote) = req.quote {
            comment.quote = quote;
        }
        if let Some(heading_opt) = req.heading {
            comment.heading = heading_opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        if let Some(block_index) = req.block_index {
            comment.block_index = block_index;
        }
        if let Some(line_start) = req.line_start {
            comment.line_start = line_start;
        }
        if let Some(line_end) = req.line_end {
            comment.line_end = line_end;
        }
        Self::validate_doc_comment_ranges(
            comment.block_index,
            comment.line_start,
            comment.line_end,
        )?;
        comment.updated_at = Utc::now().to_rfc3339();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE doc_comments
             SET quote = ?1, heading = ?2, block_index = ?3, line_start = ?4, line_end = ?5,
                 body = ?6, status = ?7, updated_at = ?8
             WHERE id = ?9",
            params![
                comment.quote,
                comment.heading,
                comment.block_index,
                comment.line_start,
                comment.line_end,
                comment.body,
                comment.status,
                comment.updated_at,
                comment.id
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(comment))
    }

    pub fn delete_doc_comment(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let affected = conn
            .execute("DELETE FROM doc_comments WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(affected > 0)
    }

    pub fn mark_doc_comments_sent(
        &self,
        chat_id: &str,
        comment_ids: &[String],
        sent_message_id: Option<&str>,
    ) -> Result<Vec<DocComment>, String> {
        let mut unique_ids: Vec<String> = Vec::new();
        for cid in comment_ids {
            let trimmed = cid.trim();
            if !trimmed.is_empty() && !unique_ids.iter().any(|existing| existing == trimmed) {
                unique_ids.push(trimmed.to_string());
            }
        }
        if unique_ids.is_empty() {
            return Ok(vec![]);
        }

        let clean_msg_id = sent_message_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let now = Utc::now().to_rfc3339();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut updated: Vec<DocComment> = Vec::new();
        for cid in &unique_ids {
            let affected = conn
                .execute(
                    "UPDATE doc_comments
                     SET status = 'sent',
                         sent_message_id = COALESCE(?1, sent_message_id),
                         updated_at = ?2
                     WHERE id = ?3 AND chat_id = ?4",
                    params![clean_msg_id, now, cid, chat_id],
                )
                .map_err(|e| e.to_string())?;
            if affected > 0 {
                if let Some(comment) = conn
                    .query_row(
                        "SELECT id, chat_id, file_path, quote, heading, block_index, line_start, line_end, body, status, sent_message_id, created_at, updated_at
                         FROM doc_comments WHERE id = ?1 AND chat_id = ?2",
                        params![cid, chat_id],
                        Self::map_doc_comment_row,
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                {
                    updated.push(comment);
                }
            }
        }
        Ok(updated)
    }

    fn map_claude_desktop_handoff_row(
        r: &rusqlite::Row<'_>,
    ) -> rusqlite::Result<ClaudeDesktopHandoff> {
        Ok(ClaudeDesktopHandoff {
            id: r.get(0)?,
            title: r.get(1)?,
            prompt: r.get(2)?,
            ticket_code: r.get(3)?,
            ticket_url: r.get(4)?,
            project_id: r.get(5)?,
            source_chat_id: r.get(6)?,
            claude_chat_url: r.get(7)?,
            artifact_url: r.get(8)?,
            archived: r.get::<_, i64>(9)? != 0,
            created_at: r.get(10)?,
            updated_at: r.get(11)?,
        })
    }

    pub fn list_claude_desktop_handoffs(
        &self,
        include_archived: bool,
    ) -> Result<Vec<ClaudeDesktopHandoff>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let sql = if include_archived {
            "SELECT id, title, prompt, ticket_code, ticket_url, project_id, source_chat_id, claude_chat_url, artifact_url, archived, created_at, updated_at
             FROM claude_desktop_handoffs
             ORDER BY archived ASC, updated_at DESC"
        } else {
            "SELECT id, title, prompt, ticket_code, ticket_url, project_id, source_chat_id, claude_chat_url, artifact_url, archived, created_at, updated_at
             FROM claude_desktop_handoffs
             WHERE archived = 0
             ORDER BY updated_at DESC"
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], Self::map_claude_desktop_handoff_row)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn get_claude_desktop_handoff(
        &self,
        id: &str,
    ) -> Result<Option<ClaudeDesktopHandoff>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, title, prompt, ticket_code, ticket_url, project_id, source_chat_id, claude_chat_url, artifact_url, archived, created_at, updated_at
             FROM claude_desktop_handoffs
             WHERE id = ?1",
            params![id],
            Self::map_claude_desktop_handoff_row,
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_claude_desktop_handoff(
        &self,
        req: CreateClaudeDesktopHandoffReq,
    ) -> Result<ClaudeDesktopHandoff, String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let title = {
            let trimmed = req.title.trim();
            if trimmed.is_empty() {
                "Claude Desktop handoff".to_string()
            } else {
                trimmed.chars().take(180).collect()
            }
        };
        let prompt = req.prompt.trim().to_string();
        let ticket_code = normalize_optional_text(req.ticket_code.as_deref());
        let ticket_url = normalize_optional_text(req.ticket_url.as_deref());
        let project_id = normalize_optional_text(req.project_id.as_deref());
        let source_chat_id = normalize_optional_text(req.source_chat_id.as_deref());
        let claude_chat_url = normalize_optional_text(req.claude_chat_url.as_deref());
        let artifact_url = normalize_optional_text(req.artifact_url.as_deref());

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO claude_desktop_handoffs
             (id, title, prompt, ticket_code, ticket_url, project_id, source_chat_id, claude_chat_url, artifact_url, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11)",
            params![
                id,
                title,
                prompt,
                ticket_code,
                ticket_url,
                project_id,
                source_chat_id,
                claude_chat_url,
                artifact_url,
                now,
                now
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(ClaudeDesktopHandoff {
            id,
            title,
            prompt,
            ticket_code,
            ticket_url,
            project_id,
            source_chat_id,
            claude_chat_url,
            artifact_url,
            archived: false,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn update_claude_desktop_handoff(
        &self,
        id: &str,
        req: UpdateClaudeDesktopHandoffReq,
    ) -> Result<Option<ClaudeDesktopHandoff>, String> {
        let Some(mut existing) = self.get_claude_desktop_handoff(id)? else {
            return Ok(None);
        };
        if let Some(title) = req.title {
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                existing.title = trimmed.chars().take(180).collect();
            }
        }
        if let Some(url_opt) = req.claude_chat_url {
            existing.claude_chat_url = normalize_optional_text(url_opt.as_deref());
        }
        if let Some(artifact_opt) = req.artifact_url {
            existing.artifact_url = normalize_optional_text(artifact_opt.as_deref());
        }
        if let Some(archived) = req.archived {
            existing.archived = archived;
        }
        existing.updated_at = Utc::now().to_rfc3339();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE claude_desktop_handoffs
             SET title = ?1, claude_chat_url = ?2, artifact_url = ?3, archived = ?4, updated_at = ?5
             WHERE id = ?6",
            params![
                existing.title,
                existing.claude_chat_url,
                existing.artifact_url,
                existing.archived as i64,
                existing.updated_at,
                id
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(Some(existing))
    }

    pub fn delete_claude_desktop_handoff(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let affected = conn
            .execute("DELETE FROM claude_desktop_handoffs WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(affected > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chat_and_message_crud_and_cascade() {
        let db = Database::open_in_memory().unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Hello World".into()),
                model: Some("neon".into()),
                project_id: None,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(chat.title, "Hello World");

        let m1 = db
            .create_message(&chat.id, "user", "First question", None, vec![])
            .unwrap();
        let m2 = db
            .create_message(
                &chat.id,
                "assistant",
                "First answer",
                Some("neon"),
                vec![],
            )
            .unwrap();
        assert_eq!(db.list_messages(&chat.id).unwrap().len(), 2);

        let updated = db.update_message(&m1.id, "Edited question").unwrap().unwrap();
        assert_eq!(updated.content, "Edited question");

        let deleted_last = db.delete_last_assistant_message(&chat.id).unwrap();
        assert_eq!(deleted_last, Some(m2.id));
        assert_eq!(db.list_messages(&chat.id).unwrap().len(), 1);

        assert!(db.delete_chat(&chat.id).unwrap());
        assert!(db.list_messages(&chat.id).unwrap().is_empty());
    }

    #[test]
    fn test_project_crud_and_unlink_on_delete() {
        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectReq {
                name: "Clankers".into(),
                description: "Main repo".into(),
                path: Some("/tmp/clankers".into()),
                color: "#1884fc".into(),
            })
            .unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Repo chat".into()),
                model: None,
                project_id: Some(proj.id.clone()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(chat.project_id.as_deref(), Some(proj.id.as_str()));

        assert!(db.delete_project(&proj.id).unwrap());
        let reloaded = db.get_chat(&chat.id).unwrap().unwrap();
        assert_eq!(reloaded.project_id, None);
    }

    #[test]
    fn test_settings_ignores_legacy_fields() {
        let db = Database::open_in_memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('app', ?1)",
                params![r#"{"theme":"Dark","accent":"Blue","cloud_gcp_zone":"us-central1-a","claude_permission_mode":"accept-edits","antigravity_model":"hydrogen"}"#],
            )
            .unwrap();
        }
        let s = db.get_settings().unwrap();
        assert_eq!(s.theme, "Dark");
        assert_eq!(s.accent, "Blue");
        assert_eq!(s.claude_permission_mode, "acceptEdits");
        assert_eq!(s.antigravity_model, "hydrogen");
    }

    #[test]
    fn test_search_chats_and_messages() {
        let db = Database::open_in_memory().unwrap();
        let c = db
            .create_chat(CreateChatReq {
                title: Some("Rust Refactor".into()),
                model: None,
                project_id: None,
                ..Default::default()
            })
            .unwrap();
        db.create_message(&c.id, "user", "Let's simplify the axum router", None, vec![])
            .unwrap();

        let res = db.search("axum").unwrap();
        assert_eq!(res.messages.len(), 1);
        assert_eq!(res.messages[0].chat_id, c.id);

        let res2 = db.search("Refactor").unwrap();
        assert_eq!(res2.chats.len(), 1);
        assert_eq!(res2.chats[0].id, c.id);
    }

    #[test]
    fn test_patch_settings_normalizes_turbo_and_acp_permission_modes() {
        let db = Database::open_in_memory().unwrap();
        let patched = db
            .patch_settings(PatchSettingsReq {
                antigravity_permission_mode: Some("turbo".into()),
                claude_permission_mode: Some("turbo".into()),
                acp_permission_mode: Some("turbo".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(patched.antigravity_permission_mode, "bypass");
        assert_eq!(patched.claude_permission_mode, "bypassPermissions");
        assert_eq!(patched.acp_permission_mode, "bypass");

        let reloaded = db.get_settings().unwrap();
        assert_eq!(reloaded.antigravity_permission_mode, "bypass");
        assert_eq!(reloaded.claude_permission_mode, "bypassPermissions");
        assert_eq!(reloaded.acp_permission_mode, "bypass");

        let reset = db
            .patch_settings(PatchSettingsReq {
                acp_permission_mode: Some("unknown".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(reset.acp_permission_mode, "default");
    }

    #[test]
    fn test_side_chat_persists_parent_chat_id_and_quoted_text() {
        let db = Database::open_in_memory().unwrap();
        let parent = db
            .create_chat(CreateChatReq {
                title: Some("Main Thread".into()),
                ..Default::default()
            })
            .unwrap();
        let side = db
            .create_chat(CreateChatReq {
                title: Some("Side chat: personal VM".into()),
                parent_chat_id: Some(parent.id.clone()),
                quoted_text: Some("validate this on a single personal VM in days.".into()),
                ..Default::default()
            })
            .unwrap();

        assert_eq!(side.parent_chat_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(
            side.quoted_text.as_deref(),
            Some("validate this on a single personal VM in days.")
        );

        let reloaded = db.get_chat(&side.id).unwrap().unwrap();
        assert_eq!(reloaded.parent_chat_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(
            reloaded.quoted_text.as_deref(),
            Some("validate this on a single personal VM in days.")
        );

        let listed = db.list_chats().unwrap();
        let listed_side = listed.iter().find(|c| c.id == side.id).unwrap();
        assert_eq!(
            listed_side.parent_chat_id.as_deref(),
            Some(parent.id.as_str())
        );
        assert_eq!(
            listed_side.quoted_text.as_deref(),
            Some("validate this on a single personal VM in days.")
        );
    }

    #[test]
    fn test_chat_created_by_persists_and_survives_update() {
        let db = Database::open_in_memory().unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Bot Owned Chat".into()),
                created_by: Some("team:pm".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(chat.created_by.as_deref(), Some("team:pm"));

        let reloaded = db.get_chat(&chat.id).unwrap().unwrap();
        assert_eq!(reloaded.created_by.as_deref(), Some("team:pm"));

        let listed = db.list_chats().unwrap();
        assert_eq!(
            listed.iter().find(|c| c.id == chat.id).unwrap().created_by.as_deref(),
            Some("team:pm")
        );

        let updated = db
            .update_chat(
                &chat.id,
                UpdateChatReq {
                    title: Some("Renamed Bot Chat".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.created_by.as_deref(), Some("team:pm"));
    }

    #[test]
    fn test_doc_comments_crud_cascade_and_mark_sent() {
        let db = Database::open_in_memory().unwrap();
        let chat1 = db
            .create_chat(CreateChatReq {
                title: Some("Spec Chat 1".into()),
                ..Default::default()
            })
            .unwrap();
        let chat2 = db
            .create_chat(CreateChatReq {
                title: Some("Spec Chat 2".into()),
                ..Default::default()
            })
            .unwrap();

        // Validation errors on empty file_path or body
        assert!(db
            .create_doc_comment(
                &chat1.id,
                CreateDocCommentReq {
                    file_path: "   ".into(),
                    quote: String::new(),
                    heading: None,
                    block_index: None,
                    line_start: None,
                    line_end: None,
                    body: "note".into(),
                }
            )
            .is_err());
        assert!(db
            .create_doc_comment(
                &chat1.id,
                CreateDocCommentReq {
                    file_path: "docs/spec.md".into(),
                    quote: String::new(),
                    heading: None,
                    block_index: None,
                    line_start: None,
                    line_end: None,
                    body: "   ".into(),
                }
            )
            .is_err());

        // Create two comments on docs/spec.md and one on docs/other.md in chat1, plus one in chat2
        let c1 = db
            .create_doc_comment(
                &chat1.id,
                CreateDocCommentReq {
                    file_path: "docs/spec.md".into(),
                    quote: "Use polling".into(),
                    heading: Some("Architecture".into()),
                    block_index: Some(2),
                    line_start: Some(12),
                    line_end: Some(15),
                    body: "Prefer WebSockets here".into(),
                },
            )
            .unwrap();
        assert_eq!(c1.status, "open");
        assert_eq!(c1.sent_message_id, None);
        assert_eq!(c1.heading.as_deref(), Some("Architecture"));

        let c2 = db
            .create_doc_comment(
                &chat1.id,
                CreateDocCommentReq {
                    file_path: "docs/spec.md".into(),
                    quote: "Retry forever".into(),
                    heading: Some("Reliability".into()),
                    block_index: Some(5),
                    line_start: Some(30),
                    line_end: Some(32),
                    body: "Cap retries at 3".into(),
                },
            )
            .unwrap();
        let c3 = db
            .create_doc_comment(
                &chat1.id,
                CreateDocCommentReq {
                    file_path: "docs/other.md".into(),
                    quote: String::new(),
                    heading: None,
                    block_index: None,
                    line_start: None,
                    line_end: None,
                    body: "Check formatting".into(),
                },
            )
            .unwrap();
        let c_other_chat = db
            .create_doc_comment(
                &chat2.id,
                CreateDocCommentReq {
                    file_path: "docs/spec.md".into(),
                    quote: String::new(),
                    heading: None,
                    block_index: None,
                    line_start: None,
                    line_end: None,
                    body: "Other chat comment".into(),
                },
            )
            .unwrap();

        // List all vs filtered by file_path
        assert_eq!(db.list_doc_comments(&chat1.id, None).unwrap().len(), 3);
        let spec_comments = db
            .list_doc_comments(&chat1.id, Some("docs/spec.md"))
            .unwrap();
        assert_eq!(spec_comments.len(), 2);
        assert_eq!(spec_comments[0].id, c1.id);
        assert_eq!(spec_comments[1].id, c2.id);

        // Get single
        assert_eq!(db.get_doc_comment(&c1.id).unwrap().unwrap(), c1);

        // Update body, status, and clear heading
        let updated = db
            .update_doc_comment(
                &c1.id,
                UpdateDocCommentReq {
                    body: Some("Use SSE or WebSockets".into()),
                    status: Some("resolved".into()),
                    heading: Some(None),
                    line_end: Some(Some(16)),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.body, "Use SSE or WebSockets");
        assert_eq!(updated.status, "resolved");
        assert_eq!(updated.heading, None);
        assert_eq!(updated.line_end, Some(16));

        // Reject invalid status and empty body
        assert!(db
            .update_doc_comment(
                &c1.id,
                UpdateDocCommentReq {
                    status: Some("archived".into()),
                    ..Default::default()
                }
            )
            .is_err());
        assert!(db
            .update_doc_comment(
                &c1.id,
                UpdateDocCommentReq {
                    body: Some("  ".into()),
                    ..Default::default()
                }
            )
            .is_err());

        // mark_doc_comments_sent only updates matching chat_id comments
        let marked = db
            .mark_doc_comments_sent(
                &chat1.id,
                &[c1.id.clone(), c2.id.clone(), c_other_chat.id.clone()],
                Some("msg-999"),
            )
            .unwrap();
        assert_eq!(marked.len(), 2);
        assert!(marked.iter().all(|c| c.status == "sent"));
        assert!(marked
            .iter()
            .all(|c| c.sent_message_id.as_deref() == Some("msg-999")));
        // chat2 comment must remain untouched
        assert_eq!(
            db.get_doc_comment(&c_other_chat.id).unwrap().unwrap().status,
            "open"
        );

        // Delete single comment
        assert!(db.delete_doc_comment(&c3.id).unwrap());
        assert!(!db.delete_doc_comment(&c3.id).unwrap());
        assert_eq!(db.list_doc_comments(&chat1.id, None).unwrap().len(), 2);

        // Cascade delete when chat1 is deleted
        assert!(db.delete_chat(&chat1.id).unwrap());
        assert!(db.list_doc_comments(&chat1.id, None).unwrap().is_empty());
        assert_eq!(db.list_doc_comments(&chat2.id, None).unwrap().len(), 1);
    }

    #[test]
    fn test_apply_chat_evaluation_respects_title_lock_and_divergence_dismissal() {
        let dir = std::env::temp_dir().join(format!("clankers-db-title-eval-{}", Uuid::new_v4()));
        let db = Database::open(&dir).unwrap();
        let chat = db.create_chat(CreateChatReq::default()).unwrap();
        let orig_updated_at = chat.updated_at.clone();
        assert!(!chat.title_locked);
        assert!(chat.topic_divergence.is_none());

        // 1. Auto-title applies when unlocked and preserves updated_at
        let updated = db
            .apply_chat_evaluation(&chat.id, Some("Improving footer UX"), None)
            .unwrap()
            .expect("title change should return Some(chat)");
        assert_eq!(updated.title, "Improving footer UX");
        assert_eq!(updated.updated_at, orig_updated_at);

        // No-op when applying identical title
        assert!(db
            .apply_chat_evaluation(&chat.id, Some("Improving footer UX"), None)
            .unwrap()
            .is_none());

        // 2. Manual rename locks title; subsequent auto-title updates are ignored
        let renamed = db
            .update_chat(
                &chat.id,
                UpdateChatReq {
                    title: Some("My custom footer thread".into()),
                    title_locked: Some(true),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(renamed.title_locked);
        assert_eq!(renamed.title, "My custom footer thread");

        // Divergence can still surface even when title is locked
        let div_m3 = TopicDivergenceSuggestion {
            suggested_title: "Adding cancellation to dashboard".into(),
            reason: "Shifted from footer UX to dashboard cancellation.".into(),
            message_id: "msg-3".into(),
            detected_at: "2026-12-16T17:30:00Z".into(),
        };
        let with_div = db
            .apply_chat_evaluation(
                &chat.id,
                Some("Adding cancellation to dashboard"),
                Some(div_m3.clone()),
            )
            .unwrap()
            .expect("divergence should apply even when title is locked");
        assert_eq!(with_div.title, "My custom footer thread");
        assert_eq!(with_div.topic_divergence.as_ref(), Some(&div_m3));

        // 3. Dismissing clears divergence and prevents re-raising for the same message_id
        let dismissed = db
            .update_chat(
                &chat.id,
                UpdateChatReq {
                    dismiss_topic_divergence: true,
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(dismissed.topic_divergence.is_none());

        assert!(db
            .apply_chat_evaluation(&chat.id, Some("Ignored title"), Some(div_m3))
            .unwrap()
            .is_none());

        // A later message_id can surface a fresh divergence suggestion
        let div_m5 = TopicDivergenceSuggestion {
            suggested_title: "Fixing auth token refresh".into(),
            reason: "Moved onto auth token refresh.".into(),
            message_id: "msg-5".into(),
            detected_at: "2026-12-16T17:35:00Z".into(),
        };
        let fresh_div = db
            .apply_chat_evaluation(&chat.id, None, Some(div_m5.clone()))
            .unwrap()
            .expect("newer message_id divergence should surface");
        assert_eq!(fresh_div.topic_divergence.as_ref(), Some(&div_m5));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_chat_routing_suggestion_persist_dismiss_and_clear_on_switch() {
        let db = Database::open_in_memory().unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Redesigning settings modal".into()),
                model: Some("gemini-4-neon-high".into()),
                agent_id: Some("agy".into()),
                ..Default::default()
            })
            .unwrap();
        assert!(chat.routing_suggestion.is_none());

        let clank_rs = RoutingSuggestion {
            kind: "clank".into(),
            label: "Clank it".into(),
            target_agent_id: None,
            target_model: None,
            reason: "Spans visual UI and Rust backend layers.".into(),
            message_id: "m1".into(),
            detected_at: "2026-12-19T13:30:00Z".into(),
        };
        let with_rs = db
            .set_chat_routing_suggestion(&chat.id, Some(clank_rs.clone()))
            .unwrap()
            .expect("routing suggestion should be stored");
        assert_eq!(with_rs.routing_suggestion.as_ref(), Some(&clank_rs));

        // Dismissing clears suggestion and suppresses re-raising the same suggestion
        let dismissed = db
            .update_chat(
                &chat.id,
                UpdateChatReq {
                    dismiss_routing_suggestion: true,
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(dismissed.routing_suggestion.is_none());
        assert!(db
            .set_chat_routing_suggestion(&chat.id, Some(clank_rs))
            .unwrap()
            .is_none());

        // A different recommendation can still surface
        let orch_rs = RoutingSuggestion {
            kind: "orchestration".into(),
            label: "Orchestration".into(),
            target_agent_id: Some("orchestration".into()),
            target_model: None,
            reason: "Multi-file implementation suits orchestrator + sub-agent.".into(),
            message_id: "m2".into(),
            detected_at: "2026-12-19T13:35:00Z".into(),
        };
        let with_orch = db
            .set_chat_routing_suggestion(&chat.id, Some(orch_rs.clone()))
            .unwrap()
            .expect("different suggestion should surface");
        assert_eq!(with_orch.routing_suggestion.as_ref(), Some(&orch_rs));

        // Switching agent/model clears active routing_suggestion automatically
        let switched = db
            .update_chat(
                &chat.id,
                UpdateChatReq {
                    agent_id: Some("orchestration".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(switched.routing_suggestion.is_none());
    }

    #[test]
    fn test_chat_inbox_fields_persist_update_and_clear() {
        let db = Database::open_in_memory().unwrap();

        // Reject invalid inbox_state on create
        let bad_create = db.create_chat(CreateChatReq {
            title: Some("Invalid inbox".into()),
            inbox_state: Some("archived".into()),
            ..Default::default()
        });
        assert!(bad_create.is_err());

        // Create chat with inbox fields
        let created = db
            .create_chat(CreateChatReq {
                title: Some("ENG-42 Bot Prep".into()),
                created_by: Some("team:pm".into()),
                inbox_state: Some("pending".into()),
                inbox_badge: Some("Prepping".into()),
                inbox_summary: Some("Drafting spec from PM GrokBot".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(created.inbox_state.as_deref(), Some("pending"));
        assert_eq!(created.inbox_badge.as_deref(), Some("Prepping"));
        assert_eq!(
            created.inbox_summary.as_deref(),
            Some("Drafting spec from PM GrokBot")
        );

        // Reload via get_chat and list_chats
        let fetched = db.get_chat(&created.id).unwrap().unwrap();
        assert_eq!(fetched.inbox_state.as_deref(), Some("pending"));
        assert_eq!(fetched.inbox_badge.as_deref(), Some("Prepping"));
        assert_eq!(
            fetched.inbox_summary.as_deref(),
            Some("Drafting spec from PM GrokBot")
        );

        let listed = db.list_chats().unwrap();
        let listed_chat = listed.iter().find(|c| c.id == created.id).unwrap();
        assert_eq!(listed_chat.inbox_state.as_deref(), Some("pending"));
        assert_eq!(listed_chat.inbox_badge.as_deref(), Some("Prepping"));
        assert_eq!(
            listed_chat.inbox_summary.as_deref(),
            Some("Drafting spec from PM GrokBot")
        );

        // Omitting inbox fields leaves them unchanged
        let unchanged = db
            .update_chat(
                &created.id,
                UpdateChatReq {
                    title: Some("ENG-42 Bot Prep v2".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(unchanged.title, "ENG-42 Bot Prep v2");
        assert_eq!(unchanged.inbox_state.as_deref(), Some("pending"));
        assert_eq!(unchanged.inbox_badge.as_deref(), Some("Prepping"));
        assert_eq!(
            unchanged.inbox_summary.as_deref(),
            Some("Drafting spec from PM GrokBot")
        );

        // Updating badge & summary leaves inbox_state intact
        let prepped = db
            .update_chat(
                &created.id,
                UpdateChatReq {
                    inbox_badge: Some(Some("Spec ready".into())),
                    inbox_summary: Some(Some("Ready for human review".into())),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(prepped.inbox_state.as_deref(), Some("pending"));
        assert_eq!(prepped.inbox_badge.as_deref(), Some("Spec ready"));
        assert_eq!(
            prepped.inbox_summary.as_deref(),
            Some("Ready for human review")
        );

        // Invalid inbox_state on update returns Err
        let bad_update = db.update_chat(
            &created.id,
            UpdateChatReq {
                inbox_state: Some(Some("bogus".into())),
                ..Default::default()
            },
        );
        assert!(bad_update.is_err());

        // Accept and clear badge with explicit None, summary with empty string
        let accepted = db
            .update_chat(
                &created.id,
                UpdateChatReq {
                    inbox_state: Some(Some("accepted".into())),
                    inbox_badge: Some(None),
                    inbox_summary: Some(Some("   ".into())),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(accepted.inbox_state.as_deref(), Some("accepted"));
        assert_eq!(accepted.inbox_badge, None);
        assert_eq!(accepted.inbox_summary, None);

        // Clear inbox_state with explicit None
        let cleared = db
            .update_chat(
                &created.id,
                UpdateChatReq {
                    inbox_state: Some(None),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(cleared.inbox_state, None);

        // Verify double-option JSON deserialization semantics on UpdateChatReq
        let omit_req: UpdateChatReq = serde_json::from_str(r#"{"title":"Keep"}"#).unwrap();
        assert_eq!(omit_req.inbox_state, None);
        assert_eq!(omit_req.inbox_badge, None);
        assert_eq!(omit_req.inbox_summary, None);

        let null_req: UpdateChatReq =
            serde_json::from_str(r#"{"inbox_state":null,"inbox_badge":""}"#).unwrap();
        assert_eq!(null_req.inbox_state, Some(None));
        assert_eq!(null_req.inbox_badge, Some(Some(String::new())));
        assert_eq!(null_req.inbox_summary, None);

        // Verify length caps on inbox_badge (40) and inbox_summary (500)
        let long_badge = "B".repeat(80);
        let long_summary = "S".repeat(700);
        let capped = db
            .create_chat(CreateChatReq {
                title: Some("Length cap test".into()),
                inbox_state: Some("pending".into()),
                inbox_badge: Some(long_badge),
                inbox_summary: Some(long_summary),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            capped.inbox_badge.as_deref().unwrap().chars().count(),
            MAX_INBOX_BADGE_CHARS
        );
        assert_eq!(
            capped.inbox_summary.as_deref().unwrap().chars().count(),
            MAX_INBOX_SUMMARY_CHARS
        );

        // Verify inbox_draft_prompt and inbox_context_items persist, update, and clear
        let draft_ctx = AttachedContextItem {
            id: "linear-ENG-99".into(),
            kind: "linear".into(),
            ref_id: "ENG-99".into(),
            title: "ENG-99: Fix retry backoff".into(),
            subtitle: "In Progress".into(),
            url: Some("https://linear.app/acme/issue/ENG-99".into()),
            snippet: "Retry backoff should cap at 30s".into(),
            metadata: None,
        };
        let drafted = db
            .create_chat(CreateChatReq {
                title: Some("ENG-99 Draft".into()),
                inbox_state: Some("pending".into()),
                inbox_badge: Some("Suggested".into()),
                inbox_draft_prompt: Some("Investigate ENG-99 and cap retry backoff at 30s.".into()),
                inbox_context_items: vec![draft_ctx.clone()],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            drafted.inbox_draft_prompt.as_deref(),
            Some("Investigate ENG-99 and cap retry backoff at 30s.")
        );
        assert_eq!(drafted.inbox_context_items.len(), 1);
        assert_eq!(drafted.inbox_context_items[0].ref_id, "ENG-99");

        let reloaded = db.get_chat(&drafted.id).unwrap().unwrap();
        assert_eq!(reloaded.inbox_draft_prompt, drafted.inbox_draft_prompt);
        assert_eq!(reloaded.inbox_context_items.len(), 1);

        let cleared = db
            .update_chat(
                &drafted.id,
                UpdateChatReq {
                    inbox_state: Some(Some("accepted".into())),
                    inbox_draft_prompt: Some(None),
                    inbox_context_items: Some(vec![]),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(cleared.inbox_state.as_deref(), Some("accepted"));
        assert_eq!(cleared.inbox_draft_prompt, None);
        assert!(cleared.inbox_context_items.is_empty());
    }

    #[test]
    fn claude_desktop_handoffs_crud_and_archive() {
        let db = Database::open_in_memory().unwrap();
        let created = db
            .create_claude_desktop_handoff(CreateClaudeDesktopHandoffReq {
                title: "ENG-42: Design new checkout flow".into(),
                prompt: "Build the checkout prototype artifact".into(),
                ticket_code: Some("ENG-42".into()),
                ticket_url: Some("https://linear.app/team/issue/ENG-42".into()),
                artifact_url: Some("https://claude.ai/artifact/abc123".into()),
                ..Default::default()
            })
            .unwrap();
        assert!(!created.archived);
        assert_eq!(created.ticket_code.as_deref(), Some("ENG-42"));

        let active = db.list_claude_desktop_handoffs(false).unwrap();
        assert_eq!(active.len(), 1);

        let updated = db
            .update_claude_desktop_handoff(
                &created.id,
                UpdateClaudeDesktopHandoffReq {
                    claude_chat_url: Some(Some("https://claude.ai/chat/chat-999".into())),
                    archived: Some(true),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(updated.archived);
        assert_eq!(
            updated.claude_chat_url.as_deref(),
            Some("https://claude.ai/chat/chat-999")
        );

        assert!(db.list_claude_desktop_handoffs(false).unwrap().is_empty());
        assert_eq!(db.list_claude_desktop_handoffs(true).unwrap().len(), 1);
        assert!(db.delete_claude_desktop_handoff(&created.id).unwrap());
        assert!(db.list_claude_desktop_handoffs(true).unwrap().is_empty());
    }
}
