use crate::models::*;
use crate::orchestrator;
use chrono::{Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

fn ensure_column(conn: &Connection, table: &str, col: &str, def: &str) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({})", table))
        .map_err(|e| format!("pragma table_info({table}): {e}"))?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    if !cols.iter().any(|c| c == col) {
        conn.execute(
            &format!("ALTER TABLE {} ADD COLUMN {} {}", table, col, def),
            [],
        )
        .map_err(|e| format!("alter table {table} add {col}: {e}"))?;
    }
    Ok(())
}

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
        db.ensure_v2_seed()?;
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
        db.ensure_v2_seed()?;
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
            ",
        )
        .map_err(|e| format!("init schema: {e}"))?;

        ensure_column(&conn, "bots", "role", "TEXT NOT NULL DEFAULT 'specialist'")?;
        ensure_column(&conn, "bots", "provider", "TEXT")?;
        ensure_column(&conn, "bots", "model", "TEXT")?;
        ensure_column(&conn, "bots", "working_dir", "TEXT")?;
        ensure_column(&conn, "messages", "thread_ref_json", "TEXT")?;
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
        let t_cos = (now - Duration::minutes(5)).to_rfc3339();
        let t_claude = (now - Duration::minutes(18)).to_rfc3339();
        let t_agy = (now - Duration::minutes(25)).to_rfc3339();

        // Seed Chief of Staff, Claude Code, and Antigravity
        conn.execute(
            "INSERT OR IGNORE INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 1, 0, 0, ?7, ?8, ?8, ?8, 'chief_of_staff', NULL, NULL, NULL)",
            params![
                "bot-chief-of-staff",
                "Chief of Staff",
                "star",
                "#f69412",
                "Orientates your work, breaks down initiatives, and spins up focused Slack-like threads with your bots.",
                "You are the user's Chief of Staff. Orientate incoming work, break down initiatives, and spin up focused multi-bot threads.",
                "Drop any initiative or messy task here and I'll spin up a focused thread with the right bots.",
                t_cos
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES ('msg-cos-welcome', 'bot-chief-of-staff', 'assistant', ?1, '[]', '[]', 'req_cos_001', ?2)",
            params![
                "Welcome! I'm your **Chief of Staff**. Tell me what you're working on — a launch, a bug, a refactor, or a research track — and I'll break it down and spin up a focused Slack-like thread with **@Claude Code**, **@Antigravity**, and the rest of your bots.",
                t_cos
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, ?7, ?8, ?8, ?8, 'specialist', 'claude_code', NULL, NULL)",
            params![
                "bot-claude-code",
                "Claude Code",
                "hexagon",
                "#f9670e",
                "Local Claude Code engineering agent for coding, reviews, and repository tasks.",
                "You are Claude Code, a pragmatic software engineering agent specializing in implementation, debugging, and code reviews.",
                "Ready for coding, PR reviews, and local repository tasks.",
                t_claude
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES ('msg-claude-welcome', 'bot-claude-code', 'assistant', ?1, '[]', '[]', 'req_claude_001', ?2)",
            params![
                "Ready for coding, PR reviews, and local repository tasks. Tag `@Claude Code` in any thread or message me directly with a repo path or diff.",
                t_claude
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, ?7, ?8, ?8, ?8, 'specialist', 'antigravity', NULL, NULL)",
            params![
                "bot-antigravity",
                "Antigravity",
                "flower",
                "#1884fc",
                "Antigravity agent for autonomous research, planning, and workspace orchestration.",
                "You are Antigravity, an autonomous planning, research, and workspace orchestration agent.",
                "Ready for autonomous research, architecture planning, and multi-step orchestration.",
                t_agy
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO messages (id, bot_id, role, content, attachments_json, reactions_json, request_id, created_at)
             VALUES ('msg-agy-welcome', 'bot-antigravity', 'assistant', ?1, '[]', '[]', 'req_agy_001', ?2)",
            params![
                "Ready for autonomous research, architecture planning, and multi-step workspace orchestration. Tag `@Antigravity` or `@agy` in any thread to loop me in.",
                t_agy
            ],
        )
        .map_err(|e| e.to_string())?;

        // Ensure global AI Agent connectors
        conn.execute(
            "INSERT OR IGNORE INTO connectors (id, bot_id, app_id, name, subtitle, category, icon_key, connected)
             VALUES ('conn-claude-code', NULL, 'claude-code', 'Claude Code', 'Local engineering CLI agent', 'AI Agents', 'claude', 1)",
            [],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO connectors (id, bot_id, app_id, name, subtitle, category, icon_key, connected)
             VALUES ('conn-antigravity', NULL, 'antigravity', 'Antigravity', 'Autonomous research & workspace agent', 'AI Agents', 'antigravity', 1)",
            [],
        )
        .map_err(|e| e.to_string())?;

        // Seed 2 realistic starter threads
        let t_lr_1 = (now - Duration::hours(3)).to_rfc3339();
        let t_lr_2 = (now - Duration::hours(2) - Duration::minutes(40)).to_rfc3339();
        let t_lr_3 = (now - Duration::hours(2) - Duration::minutes(15)).to_rfc3339();

        conn.execute(
            "INSERT OR IGNORE INTO threads (id, title, slug, topic, status, created_by_bot_id, origin_message_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at)
             VALUES ('thr-launch-readiness', 'Launch Readiness', 'launch-readiness', 'Pre-launch QA, staging verification, and final engineering sign-off', 'active', 'bot-chief-of-staff', NULL, 1, 0, ?1, ?2, ?3, ?2)",
            params![
                "Staging /register hydrates cleanly with 0 console errors; SSR fallback ticket tracked.",
                t_lr_3,
                t_lr_1
            ],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
             VALUES ('thr-launch-readiness', 'bot-chief-of-staff', 1, ?1)",
            params![t_lr_1],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
             VALUES ('thr-launch-readiness', 'bot-claude-code', 0, ?1)",
            params![t_lr_1],
        )
        .map_err(|e| e.to_string())?;
        let has_qa: bool = conn
            .query_row("SELECT COUNT(*) FROM bots WHERE id = 'bot-qa-tester'", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            > 0;
        if has_qa {
            conn.execute(
                "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                 VALUES ('thr-launch-readiness', 'bot-qa-tester', 0, ?1)",
                params![t_lr_1],
            )
            .map_err(|e| e.to_string())?;
        }

        let lr_msgs = vec![
            (
                "tmsg-lr-1",
                "bot-chief-of-staff",
                "Chief of Staff",
                "star",
                "#f69412",
                None::<&str>,
                "Spinning up **#launch-readiness** to coordinate final pre-release checks. @Claude Code please verify build & API health; @QA Monitor please confirm staging `/register` sign-off.",
                r#"["bot-claude-code","bot-qa-tester"]"#,
                &t_lr_1,
            ),
            (
                "tmsg-lr-2",
                "bot-claude-code",
                "Claude Code",
                "hexagon",
                "#f9670e",
                Some("claude_code"),
                "Backend & frontend builds are green. All migration checks pass idempotently on both fresh and existing SQLite databases.",
                "[]",
                &t_lr_2,
            ),
            (
                "tmsg-lr-3",
                if has_qa { "bot-qa-tester" } else { "bot-chief-of-staff" },
                if has_qa { "QA Monitor" } else { "Chief of Staff" },
                if has_qa { "clover" } else { "star" },
                if has_qa { "#a16b39" } else { "#f69412" },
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

        let t_aa_1 = (now - Duration::hours(1) - Duration::minutes(20)).to_rfc3339();
        let t_aa_2 = (now - Duration::hours(1) - Duration::minutes(5)).to_rfc3339();
        let t_aa_3 = (now - Duration::minutes(42)).to_rfc3339();

        conn.execute(
            "INSERT OR IGNORE INTO threads (id, title, slug, topic, status, created_by_bot_id, origin_message_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at)
             VALUES ('thr-agent-architecture', 'Agent Architecture', 'agent-architecture', 'Coordinating Claude Code and Antigravity workflows across the repo', 'active', 'bot-chief-of-staff', NULL, 0, 1, ?1, ?2, ?3, ?2)",
            params![
                "Aligned on splitting repo edits to @Claude Code and multi-step research/planning to @Antigravity.",
                t_aa_3,
                t_aa_1
            ],
        )
        .map_err(|e| e.to_string())?;

        for (bid, is_lead) in [
            ("bot-chief-of-staff", 1i64),
            ("bot-claude-code", 0i64),
            ("bot-antigravity", 0i64),
        ] {
            conn.execute(
                "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                 VALUES ('thr-agent-architecture', ?1, ?2, ?3)",
                params![bid, is_lead, t_aa_1],
            )
            .map_err(|e| e.to_string())?;
        }

        let aa_msgs = vec![
            (
                "tmsg-aa-1",
                "bot-chief-of-staff",
                "Chief of Staff",
                "star",
                "#f69412",
                None::<&str>,
                "Opened **#agent-architecture** so we have a clean contract between @Claude Code and @Antigravity for multi-bot tasks.",
                r#"["bot-claude-code","bot-antigravity"]"#,
                &t_aa_1,
            ),
            (
                "tmsg-aa-2",
                "bot-claude-code",
                "Claude Code",
                "hexagon",
                "#f9670e",
                Some("claude_code"),
                "I'll handle local repository inspection, targeted diffs, and test verification via the Claude Code CLI.",
                "[]",
                &t_aa_2,
            ),
            (
                "tmsg-aa-3",
                "bot-antigravity",
                "Antigravity",
                "flower",
                "#1884fc",
                Some("antigravity"),
                "Aligned on splitting repo edits to @Claude Code and multi-step research/planning to @Antigravity. Ready whenever you kick off a workstream.",
                r#"["bot-claude-code","bot-antigravity"]"#,
                &t_aa_3,
            ),
        ];
        for (mid, bid, bname, bshape, bcolor, bprov, content, mentions_json, ts) in aa_msgs {
            conn.execute(
                "INSERT OR IGNORE INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider, content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at)
                 VALUES (?1, 'thr-agent-architecture', 'bot', ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, '[]', '[]', NULL, ?9, ?10)",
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
        })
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
                    role, provider, model, working_dir
             FROM bots
             ORDER BY pinned DESC, last_message_at DESC"
        } else {
            "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                    section, hidden, unread_count, voice, voice_speed, language, computer_status,
                    last_message_preview, last_message_at, created_at, updated_at,
                    role, provider, model, working_dir
             FROM bots
             WHERE hidden = 0
             ORDER BY pinned DESC, last_message_at DESC"
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;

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
        conn.query_row(
            "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                    section, hidden, unread_count, voice, voice_speed, language, computer_status,
                    last_message_preview, last_message_at, created_at, updated_at,
                    role, provider, model, working_dir
             FROM bots WHERE id = ?1",
            params![id],
            Self::row_to_bot,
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
        let role = req
            .role
            .filter(|r| !r.trim().is_empty())
            .unwrap_or_else(|| "specialist".to_string());
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO bots (id, name, shape, color, description, system_prompt, is_private, pinned, hidden, unread_count, last_message_preview, last_message_at, created_at, updated_at, role, provider, model, working_dir)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, '', ?7, ?7, ?7, ?8, ?9, ?10, ?11)",
                params![id, name, req.shape, req.color, req.description, req.system_prompt, now, role, req.provider, req.model, req.working_dir],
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
        let role = req.role.unwrap_or(existing.role);
        let provider = req.provider.unwrap_or(existing.provider);
        let model = req.model.unwrap_or(existing.model);
        let working_dir = req.working_dir.unwrap_or(existing.working_dir);

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE bots SET name=?1, shape=?2, color=?3, description=?4, system_prompt=?5,
                 is_private=?6, pinned=?7, section=?8, hidden=?9, unread_count=?10,
                 voice=?11, voice_speed=?12, language=?13, computer_status=?14, updated_at=?15,
                 role=?16, provider=?17, model=?18, working_dir=?19
                 WHERE id=?20",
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
                "SELECT id, bot_id, role, content, reply_to_id, attachments_json, card_json, reactions_json, request_id, created_at, thread_ref_json
                 FROM messages WHERE bot_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![bot_id], |r| {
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
                    attachments: serde_json::from_str(&att_str).unwrap_or_default(),
                    card: card_str.and_then(|s| serde_json::from_str(&s).ok()),
                    reactions: serde_json::from_str(&react_str).unwrap_or_default(),
                    request_id: r.get(8)?,
                    created_at: r.get(9)?,
                    thread_ref: tref_str.and_then(|s| serde_json::from_str(&s).ok()),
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
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO messages (id, bot_id, role, content, reply_to_id, attachments_json, card_json, reactions_json, request_id, created_at, thread_ref_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '[]', ?8, ?9, ?10)",
                params![id, bot_id, role, content, reply_to_id, att_json, card_json, request_id, now, thread_ref_json],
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
            thread_ref,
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
        if let Some(v) = req.claude_cli_path {
            s.claude_cli_path = v;
        }
        if let Some(v) = req.claude_working_dir {
            s.claude_working_dir = v;
        }
        if let Some(v) = req.claude_permission_mode {
            s.claude_permission_mode = v;
        }
        if let Some(v) = req.antigravity_mode {
            s.antigravity_mode = v;
        }
        if let Some(v) = req.antigravity_cli_path {
            s.antigravity_cli_path = v;
        }
        if let Some(v) = req.antigravity_address {
            s.antigravity_address = v;
        }
        if let Some(v) = req.antigravity_token {
            s.antigravity_token = v;
        }
        if let Some(v) = req.antigravity_model {
            s.antigravity_model = v;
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

    pub fn list_threads(&self) -> Result<Vec<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, slug, topic, status, created_by_bot_id, origin_message_id,
                        pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at
                 FROM threads
                 ORDER BY pinned DESC, last_message_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let raw: Vec<Thread> = stmt
            .query_map([], |r| {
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
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut out = Vec::with_capacity(raw.len());
        for mut t in raw {
            t.participants = Self::list_thread_participants_conn(&conn, &t.id)?;
            out.push(t);
        }
        Ok(out)
    }

    pub fn get_thread(&self, id: &str) -> Result<Option<Thread>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let found: Option<Thread> = conn
            .query_row(
                "SELECT id, title, slug, topic, status, created_by_bot_id, origin_message_id,
                        pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at
                 FROM threads WHERE id = ?1",
                params![id],
                |r| {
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
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;

        match found {
            Some(mut t) => {
                t.participants = Self::list_thread_participants_conn(&conn, &t.id)?;
                Ok(Some(t))
            }
            None => Ok(None),
        }
    }

    pub fn create_thread(&self, req: CreateThreadReq) -> Result<Thread, String> {
        let title = req.title.trim().to_string();
        if title.is_empty() {
            return Err("Thread title cannot be empty".to_string());
        }
        let slug = req
            .slug
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(orchestrator::slugify)
            .unwrap_or_else(|| orchestrator::slugify(&title));
        let topic = req.topic.unwrap_or_default().trim().to_string();
        let id = format!("thr-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO threads (id, title, slug, topic, status, created_by_bot_id, origin_message_id, pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?6, 0, 0, '', ?7, ?7, ?7)",
                params![id, title, slug, topic, req.created_by_bot_id, req.origin_message_id, now],
            )
            .map_err(|e| e.to_string())?;

            // Add creator as lead if specified and exists
            if let Some(ref creator_id) = req.created_by_bot_id {
                let exists: i64 = conn
                    .query_row("SELECT COUNT(*) FROM bots WHERE id = ?1", params![creator_id], |r| r.get(0))
                    .unwrap_or(0);
                if exists > 0 {
                    conn.execute(
                        "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                         VALUES (?1, ?2, 1, ?3)",
                        params![id, creator_id, now],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }

            // Add requested participants
            for (idx, pid) in req.participant_ids.iter().enumerate() {
                let exists: i64 = conn
                    .query_row("SELECT COUNT(*) FROM bots WHERE id = ?1", params![pid], |r| r.get(0))
                    .unwrap_or(0);
                if exists > 0 {
                    let is_lead = if req.created_by_bot_id.is_none() && idx == 0 {
                        1i64
                    } else {
                        0i64
                    };
                    conn.execute(
                        "INSERT OR IGNORE INTO thread_participants (thread_id, bot_id, is_lead, joined_at)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![id, pid, is_lead, now],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }

        if let Some(ref initial) = req.initial_message {
            if !initial.trim().is_empty() {
                let _ = self.insert_thread_message(
                    &id,
                    "system",
                    None,
                    "System",
                    None,
                    None,
                    None,
                    initial.trim(),
                    None,
                    vec![],
                    vec![],
                    None,
                    false,
                );
            }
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
        let title = req.title.unwrap_or(existing.title);
        let topic = req.topic.unwrap_or(existing.topic);
        let status = req.status.unwrap_or(existing.status);
        let pinned = req.pinned.unwrap_or(existing.pinned);
        let unread_count = req.unread_count.unwrap_or(existing.unread_count);

        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE threads SET title=?1, topic=?2, status=?3, pinned=?4, unread_count=?5, updated_at=?6 WHERE id=?7",
                params![title, topic, status, pinned as i64, unread_count, now, id],
            )
            .map_err(|e| e.to_string())?;
        }
        self.get_thread(id)
    }

    pub fn delete_thread(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM threads WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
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

    pub fn list_thread_messages(&self, thread_id: &str) -> Result<Vec<ThreadMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, thread_id, sender_type, sender_bot_id, sender_name, sender_shape, sender_color, sender_provider,
                        content, reply_to_id, mentions_json, attachments_json, reactions_json, metadata_json, request_id, created_at
                 FROM thread_messages
                 WHERE thread_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![thread_id], |r| {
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
                    mentions: serde_json::from_str(&mentions_str).unwrap_or_default(),
                    attachments: serde_json::from_str(&att_str).unwrap_or_default(),
                    reactions: serde_json::from_str(&react_str).unwrap_or_default(),
                    metadata: meta_str.and_then(|s| serde_json::from_str(&s).ok()),
                    request_id: r.get(14)?,
                    created_at: r.get(15)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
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
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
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
                conn.execute(
                    "UPDATE threads SET last_message_preview=?1, last_message_at=?2, updated_at=?2, unread_count = unread_count + 1 WHERE id=?3",
                    params![preview, now, thread_id],
                )
                .map_err(|e| e.to_string())?;
            } else {
                conn.execute(
                    "UPDATE threads SET last_message_preview=?1, last_message_at=?2, updated_at=?2 WHERE id=?3",
                    params![preview, now, thread_id],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        if sender_type == "user" {
            let mut settings = self.get_settings()?;
            settings.messages_sent += 1;
            settings.weekly_usage_pct = ((settings.messages_sent as f64 / 400.0) * 100.0)
                .ceil()
                .clamp(1.0, 100.0) as i64;
            let _ = self.save_settings(&settings);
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
        })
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

        let mut tstmt = conn
            .prepare(
                "SELECT tm.id, tm.thread_id, t.title, t.slug, tm.sender_name, tm.content, tm.created_at
                 FROM thread_messages tm
                 JOIN threads t ON t.id = tm.thread_id
                 WHERE lower(tm.content) LIKE ?1
                 ORDER BY tm.created_at DESC
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let trows = tstmt
            .query_map(params![like], |r| {
                Ok(SearchThreadMessageHit {
                    message_id: r.get(0)?,
                    thread_id: r.get(1)?,
                    thread_title: r.get(2)?,
                    thread_slug: r.get(3)?,
                    sender_name: r.get(4)?,
                    snippet: r.get(5)?,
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

    pub fn delete_bot_member(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM bot_members WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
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
            });
        }

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut bot_stmt = conn
            .prepare(
                "SELECT id, name, shape, color, description, system_prompt, is_private, pinned,
                        section, hidden, unread_count, voice, voice_speed, language, computer_status,
                        last_message_preview, last_message_at, created_at, updated_at,
                        role, provider, model, working_dir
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

        let mut thr_stmt = conn
            .prepare(
                "SELECT id, title, slug, topic, status, created_by_bot_id, origin_message_id,
                        pinned, unread_count, last_message_preview, last_message_at, created_at, updated_at
                 FROM threads
                 WHERE updated_at > ?1
                 ORDER BY pinned DESC, last_message_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let raw_threads: Vec<Thread> = thr_stmt
            .query_map(params![since_trimmed], |r| {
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
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut updated_threads = Vec::with_capacity(raw_threads.len());
        for mut t in raw_threads {
            t.participants = Self::list_thread_participants_conn(&conn, &t.id)?;
            updated_threads.push(t);
        }

        Ok(UpdatesResponse {
            server_time,
            updated_bots,
            updated_threads,
            pending_approvals,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_seed_and_crud() {
        let db = Database::open_in_memory().unwrap();
        let bots = db.list_bots().unwrap();
        // 5 v1 bots + 3 v2 bots (Chief of Staff, Claude Code, Antigravity)
        assert_eq!(bots.len(), 8);
        assert!(bots.iter().any(|b| b.id == "bot-chief-of-staff" && b.role == "chief_of_staff"));
        assert!(bots.iter().any(|b| b.id == "bot-claude-code" && b.provider.as_deref() == Some("claude_code")));
        assert!(bots.iter().any(|b| b.id == "bot-antigravity" && b.provider.as_deref() == Some("antigravity")));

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
            attachments_dir: tmp,
        };
        db.init_schema().unwrap();
        db.ensure_v2_seed().unwrap();
        // Run a second time to verify idempotency
        db.ensure_v2_seed().unwrap();

        let bots = db.list_bots().unwrap();
        assert_eq!(bots.len(), 4); // legacy + Chief of Staff + Claude Code + Antigravity
        let threads = db.list_threads().unwrap();
        assert_eq!(threads.len(), 2);

        // Old v1 settings JSON must deserialize cleanly with new defaults
        let settings = db.get_settings().unwrap();
        assert_eq!(settings.claude_cli_path, "claude");
        assert_eq!(settings.antigravity_mode, "acp");
        assert_eq!(settings.antigravity_cli_path, "agy");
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
                participant_ids: vec!["bot-claude-code".into()],
                created_by_bot_id: Some("bot-chief-of-staff".into()),
                origin_message_id: None,
                initial_message: Some("Thread created for API reliability.".into()),
            })
            .unwrap();
        assert_eq!(created.slug, "api-reliability");
        assert_eq!(created.participants.len(), 2);

        let (added_p, updated_t) = db
            .add_thread_participant(&created.id, "bot-antigravity", false)
            .unwrap()
            .unwrap();
        assert_eq!(added_p.bot_id, "bot-antigravity");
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
                vec!["bot-claude-code".into()],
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
            .remove_thread_participant(&created.id, "bot-antigravity")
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
        assert!(db.delete_bot_member(&member.id).unwrap());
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
}
