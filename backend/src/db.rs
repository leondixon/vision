use crate::models::*;
use chrono::{Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone)]
pub struct Database {
    pub conn: Arc<Mutex<Connection>>,
    pub attachments_dir: PathBuf,
}

impl Database {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("create data dir: {e}"))?;
        let attachments_dir = data_dir.join("attachments");
        fs::create_dir_all(&attachments_dir).map_err(|e| format!("create attachments dir: {e}"))?;

        let db_path = data_dir.join("clankers.db");
        let conn = Connection::open(db_path).map_err(|e| format!("open sqlite: {e}"))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            attachments_dir,
        };
        db.init_schema()?;
        db.seed_if_empty()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let tmp = std::env::temp_dir().join(format!("clankers-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            attachments_dir: tmp,
        };
        db.init_schema()?;
        db.seed_if_empty()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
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
            ",
        )
        .map_err(|e| format!("init schema: {e}"))?;
        Ok(())
    }

    fn seed_if_empty(&self) -> Result<(), String> {
        let count: i64 = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0))
                .map_err(|e| e.to_string())?
        };
        if count > 0 {
            return Ok(());
        }

        // Write a crisp sample preview SVG image for QA Monitor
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
        let t_slack = (now - Duration::minutes(12)).to_rfc3339();
        let t_qa_1 = (now - Duration::days(8)).to_rfc3339();
        let t_qa_2 = (now - Duration::days(1) - Duration::hours(13)).to_rfc3339();
        let t_qa_3 = (now - Duration::hours(13)).to_rfc3339();
        let t_scout = (now - Duration::days(1)).to_rfc3339();
        let t_linear = (now - Duration::days(2)).to_rfc3339();
        let t_inbox = (now - Duration::days(3)).to_rfc3339();

        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // Save default settings
        let default_settings = AppSettings::default();
        let settings_json = serde_json::to_string(&default_settings).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('app', ?1)",
            params![settings_json],
        )
        .map_err(|e| e.to_string())?;

        // Seed 5 bots
        let bots = vec![
            (
                "bot-slack-pulse",
                "Slack Pulse",
                "hexagon",
                "#fc2c3e",
                "Monitors Slack channels for urgent mentions and daily summaries.",
                "You are Slack Pulse, a concise Slack triage assistant.",
                1i64,
                "Nothing urgent came in this morning...",
                &t_slack,
            ),
            (
                "bot-qa-tester",
                "QA Monitor",
                "clover",
                "#a16b39",
                "",
                "You are QA Monitor, an automated staging web QA tester.",
                0i64,
                "One change on staging today: in a real browser...",
                &t_qa_3,
            ),
            (
                "bot-research-scout",
                "Research Scout",
                "circle",
                "#ffffff",
                "Tracks product benchmarks, competitor updates, and deep research.",
                "You are Research Scout, a crisp research analyst.",
                0i64,
                "Nothing from yesterday's benchmark run flagged...",
                &t_scout,
            ),
            (
                "bot-linear-delivery",
                "Linear Delivery",
                "droplet",
                "#1884fc",
                "Keeps track of Linear sprint velocity, blockers, and PR merges.",
                "You are Linear Delivery, an engineering workflow assistant.",
                0i64,
                "I've paused all my Linear automations until Monday.",
                &t_linear,
            ),
            (
                "bot-inbox",
                "Inbox",
                "hexagon",
                "#1884fc",
                "General-purpose personal inbox for quick notes, travel plans, and tasks.",
                "You are Inbox, a helpful personal assistant.",
                0i64,
                "If you tell me your travel plans, I can organize them.",
                &t_inbox,
            ),
        ];

        for (id, name, shape, color, desc, prompt, unread, preview, ts) in bots {
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, ?7, ?8, ?9, ?9, ?9)",
                params![id, name, shape, color, desc, prompt, unread, preview, ts],
            )
            .map_err(|e| e.to_string())?;
        }

        // Seed messages for QA Monitor (selected by default on first launch)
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
             VALUES (?1, 'bot-qa-tester', 'assistant', ?2, '[]', '[]', ?3, ?4)",
            params![
                "msg-qa-1",
                "No new bugs on staging today. Everything on the 18 Nov list is still open, and the `/register` page still loads as just \"Loading...\" until the app's scripts run, as traced earlier.",
                "req_qa_001",
                t_qa_1
            ],
        ).map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES (?1, 'bot-qa-tester', 'assistant', ?2, ?3, '[]', ?4, ?5)",
            params![
                "msg-qa-2",
                "One change on staging today: in a real browser, `/register` now loads the full sign-up form instead of hanging on \"Loading...\". I saw no errors. The server still sends just \"Loading...\" in the HTML, though, so anyone on a slow connection or with JavaScript off will still see it. Everything else from the 18 Nov list is still open, and I found no new bugs.",
                att_json,
                "req_qa_002",
                t_qa_3
            ],
        ).map_err(|e| e.to_string())?;

        // Seed a routine for QA Monitor
        conn.execute(
            "INSERT INTO routines (id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, created_at)
             VALUES ('rtn-qa-1', 'bot-qa-tester', 'Daily staging QA', 'Weekdays around 9:00 AM', 'Run a quick check on staging and report any regressions.', 1, 1440, ?1)",
            params![t_qa_2],
        ).map_err(|e| e.to_string())?;

        // Seed starter messages for the other bots
        let other_msgs = vec![
            ("msg-slack-1", "bot-slack-pulse", "Nothing urgent came in this morning. Two threads in `#engineering` are waiting on a quick thumbs-up whenever you have a minute.", &t_slack),
            ("msg-scout-1", "bot-research-scout", "Nothing from yesterday's benchmark run flagged a regression. Let me know if you want a side-by-side latency breakdown.", &t_scout),
            ("msg-linear-1", "bot-linear-delivery", "I've paused all my Linear automations until Monday. Say the word if you want me to resume sprint triage earlier.", &t_linear),
            ("msg-inbox-1", "bot-inbox", "If you tell me your travel plans or drop a quick note here, I'll organize it and keep track of follow-ups.", &t_inbox),
        ];
        for (mid, bid, content, ts) in other_msgs {
            conn.execute(
                "INSERT INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
                 VALUES (?1, ?2, 'assistant', ?3, '[]', '[]', ?4, ?5)",
                params![mid, bid, content, format!("req_{}", mid), ts],
            ).map_err(|e| e.to_string())?;
        }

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

        Ok(())
    }

    pub fn list_bots(&self) -> Result<Vec<Bot>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                        section, hidden, unread_count, voice, voice_speed, language, computer_status,
                        last_message_preview, last_message_at, created_at, updated_at
                 FROM bots
                 WHERE hidden = 0
                 ORDER BY pinned DESC, last_message_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |r| {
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
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_bot(&self, id: &str) -> Result<Option<Bot>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                    section, hidden, unread_count, voice, voice_speed, language, computer_status,
                    last_message_preview, last_message_at, created_at, updated_at
             FROM bots WHERE id = ?1",
            params![id],
            |r| {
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
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_bot(&self, req: CreateBotReq) -> Result<Bot, String> {
        let id = format!("bot-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Bot name cannot be empty".to_string());
        }
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, '', ?7, ?7, ?7)",
                params![id, name, req.shape, req.color, req.description, req.system_prompt, now],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_bot(&id)?.ok_or_else(|| "Bot not found".to_string())
    }

    pub fn update_bot(&self, id: &str, req: UpdateBotReq) -> Result<Option<Bot>, String> {
        let existing = match self.get_bot(id)? {
            Some(b) => b,
            None => return Ok(None),
        };
        let now = Utc::now().to_rfc3339();
        let name = req.name.unwrap_or(existing.name);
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

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE bots SET name=?1, shape=?2, color=?3, description=?4, system_prompt=?5,
                 is_private=?6, pinned=?7, section=?8, hidden=?9, unread_count=?10,
                 voice=?11, voice_speed=?12, language=?13, computer_status=?14, updated_at=?15
                 WHERE id=?16",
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
                    id
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_bot(id)
    }

    pub fn delete_bot(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM bots WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn list_messages(&self, bot_id: &str) -> Result<Vec<Message>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, bot_id, role, content, reply_to_id, attachments_json, card_json, reactions_json, request_id, created_at
                 FROM messages WHERE bot_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![bot_id], |r| {
                let att_str: String = r.get(5)?;
                let card_str: Option<String> = r.get(6)?;
                let react_str: String = r.get(7)?;
                Ok(Message {
                    id: r.get(0)?,
                    bot_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    reply_to_id: r.get(4)?,
                    attachments: serde_json::from_str(&att_str).unwrap_or_default(),
                    card: card_str.and_then(|s| serde_json::from_str(&s).ok()),
                    reactions: serde_json::from_str(&react_str).unwrap_or_default(),
                    request_id: r.get(8)?,
                    created_at: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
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
        let id = format!("msg-{}", Uuid::new_v4());
        let request_id = format!("req_{}", &Uuid::new_v4().to_string()[..12]);
        let now = Utc::now().to_rfc3339();
        let att_json = serde_json::to_string(&attachments).map_err(|e| e.to_string())?;
        let card_json = card
            .as_ref()
            .map(|c| serde_json::to_string(c).unwrap_or_default());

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
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO messages (id, bot_id, role, content, reply_to_id, attachments_json, card_json, reactions_json, request_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '[]', ?8, ?9)",
                params![id, bot_id, role, content, reply_to_id, att_json, card_json, request_id, now],
            )
            .map_err(|e| e.to_string())?;

            if increment_unread {
                conn.execute(
                    "UPDATE bots SET last_message_preview=?1, last_message_at=?2, updated_at=?2, unread_count = unread_count + 1 WHERE id=?3",
                    params![preview, now, bot_id],
                )
                .map_err(|e| e.to_string())?;
            } else {
                conn.execute(
                    "UPDATE bots SET last_message_preview=?1, last_message_at=?2, updated_at=?2 WHERE id=?3",
                    params![preview, now, bot_id],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        // Increment usage counter for user messages
        if role == "user" {
            let mut settings = self.get_settings()?;
            settings.messages_sent += 1;
            settings.weekly_usage_pct = ((settings.messages_sent as f64 / 400.0) * 100.0)
                .ceil()
                .clamp(1.0, 100.0) as i64;
            let _ = self.save_settings(&settings);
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
        })
    }

    pub fn dismiss_open_cards(&self, bot_id: &str) -> Result<(), String> {
        let msgs = self.list_messages(bot_id)?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        for m in msgs {
            if let Some(mut card) = m.card {
                if !card.dismissed && card.answered_index.is_none() {
                    card.dismissed = true;
                    card.options.retain(|o| !o.is_other);
                    let card_json = serde_json::to_string(&card).map_err(|e| e.to_string())?;
                    conn.execute(
                        "UPDATE messages SET card_json = ?1 WHERE id = ?2",
                        params![card_json, m.id],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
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
        let id = format!("rtn-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO routines (id, bot_id, title, schedule_label, prompt, enabled, interval_minutes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                bot_id,
                req.title,
                req.schedule_label,
                req.prompt,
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
        let id = format!("skl-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO skills (id, bot_id, name, description, instructions, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
            params![id, bot_id, req.name, req.description, req.instructions, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(Skill {
            id,
            bot_id: bot_id.to_string(),
            name: req.name,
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

    // Connectors
    pub fn list_connectors(&self, bot_id: Option<&str>) -> Result<Vec<Connector>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        if let Some(bid) = bot_id {
            let mut stmt = conn
                .prepare("SELECT id, bot_id, app_id, name, subtitle, category, icon_key, connected FROM connectors WHERE bot_id = ?1")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![bid], |r| {
                    Ok(Connector {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        app_id: r.get(2)?,
                        name: r.get(3)?,
                        subtitle: r.get(4)?,
                        category: r.get(5)?,
                        icon_key: r.get(6)?,
                        connected: r.get::<_, i64>(7)? != 0,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        } else {
            let mut stmt = conn
                .prepare("SELECT id, bot_id, app_id, name, subtitle, category, icon_key, connected FROM connectors WHERE bot_id IS NULL")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(Connector {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        app_id: r.get(2)?,
                        name: r.get(3)?,
                        subtitle: r.get(4)?,
                        category: r.get(5)?,
                        icon_key: r.get(6)?,
                        connected: r.get::<_, i64>(7)? != 0,
                    })
                })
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
                "SELECT id, bot_id, app_id, name, subtitle, category, icon_key, connected FROM connectors WHERE id = ?1",
                params![id],
                |r| {
                    Ok(Connector {
                        id: r.get(0)?,
                        bot_id: r.get(1)?,
                        app_id: r.get(2)?,
                        name: r.get(3)?,
                        subtitle: r.get(4)?,
                        category: r.get(5)?,
                        icon_key: r.get(6)?,
                        connected: r.get::<_, i64>(7)? != 0,
                    })
                },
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
        let id = format!("bconn-{}", Uuid::new_v4());
        let icon_key = if req.icon_key.is_empty() {
            req.app_id.clone()
        } else {
            req.icon_key
        };
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO connectors (id, bot_id, app_id, name, subtitle, category, icon_key, connected)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
            params![id, bot_id, req.app_id, req.name, req.subtitle, req.category, icon_key],
        )
        .map_err(|e| e.to_string())?;
        Ok(Connector {
            id,
            bot_id: Some(bot_id.to_string()),
            app_id: req.app_id,
            name: req.name,
            subtitle: req.subtitle,
            category: req.category,
            icon_key,
            connected: true,
        })
    }

    pub fn delete_connector(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM connectors WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // Vault
    pub fn list_vault(&self, bot_id: Option<&str>) -> Result<Vec<VaultEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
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
                out.push(r.map_err(|e| e.to_string())?);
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
                out.push(r.map_err(|e| e.to_string())?);
            }
        }
        Ok(out)
    }

    pub fn create_vault(&self, req: CreateVaultReq) -> Result<VaultEntry, String> {
        let id = format!("vlt-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO vault_entries (id, bot_id, label, url, username, password, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, req.bot_id, req.label, req.url, req.username, req.password, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(VaultEntry {
            id,
            bot_id: req.bot_id,
            label: req.label,
            url: req.url,
            username: req.username,
            password: req.password,
            created_at: now,
        })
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
        match val {
            Some(s) => Ok(serde_json::from_str(&s).unwrap_or_default()),
            None => Ok(AppSettings::default()),
        }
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
        if let Some(v) = req.provider {
            s.provider = v;
        }
        if let Some(v) = req.model {
            s.model = v;
        }
        if let Some(v) = req.api_key {
            s.api_key = v;
        }
        if let Some(v) = req.base_url {
            s.base_url = v;
        }
        self.save_settings(&s)?;
        Ok(s)
    }

    pub fn search(&self, query: &str) -> Result<SearchResults, String> {
        let q = query.trim().to_lowercase();
        let all_bots = self.list_bots()?;
        if q.is_empty() {
            return Ok(SearchResults {
                bots: all_bots,
                messages: Vec::new(),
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

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let like = format!("%{}%", q);
        let mut stmt = conn
            .prepare(
                "SELECT m.id, m.bot_id, b.name, b.shape, b.color, m.content, m.created_at
                 FROM messages m
                 JOIN bots b ON b.id = m.bot_id
                 WHERE lower(m.content) LIKE ?1 AND b.hidden = 0
                 ORDER BY m.created_at DESC
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![like], |r| {
                Ok(SearchMessageHit {
                    message_id: r.get(0)?,
                    bot_id: r.get(1)?,
                    bot_name: r.get(2)?,
                    bot_shape: r.get(3)?,
                    bot_color: r.get(4)?,
                    snippet: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut messages = Vec::new();
        for r in rows {
            messages.push(r.map_err(|e| e.to_string())?);
        }
        Ok(SearchResults { bots, messages })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_seed_and_crud() {
        let db = Database::open_in_memory().unwrap();
        let bots = db.list_bots().unwrap();
        assert_eq!(bots.len(), 5);

        let created = db
            .create_bot(CreateBotReq {
                name: "Test Bot".into(),
                shape: "pentagon".into(),
                color: "#fc2c3e".into(),
                description: "Testing".into(),
                system_prompt: String::new(),
            })
            .unwrap();
        assert_eq!(created.name, "Test Bot");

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
}
