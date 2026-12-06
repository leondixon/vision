#[path = "../feedback.rs"]
mod feedback;

use feedback::{
    anonymize_text, extract_workflow_goal_assessment, normalize_lesson_key, normalize_polarity,
    BotLesson,
};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedThreadMeta {
    pub id: String,
    pub title: String,
    pub slug: String,
    pub topic: String,
    pub status: String,
    pub execution_mode: String,
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub project_names: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_message_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedMessage {
    pub id: String,
    pub sender_type: String,
    pub sender_bot_id: Option<String>,
    pub sender_name: String,
    pub content: String,
    pub reply_to_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedDecision {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub status: String,
    pub resolution: String,
    pub category: String,
    pub created_at: String,
    pub updated_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExportRecord {
    Thread {
        thread: ExportedThreadMeta,
        workflow_assessment: Option<Value>,
        messages: Vec<ExportedMessage>,
        decisions: Vec<ExportedDecision>,
    },
    Lesson {
        lesson: BotLesson,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadStats {
    pub total_threads: usize,
    pub total_messages: usize,
    pub user_messages: usize,
    pub bot_messages: usize,
    pub system_messages: usize,
    pub avg_messages_per_thread: f64,
    pub stage_counts: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionStats {
    pub total_decisions: usize,
    pub open_decisions: usize,
    pub resolved_decisions: usize,
    pub resolution_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowStats {
    pub threads_with_assessment: usize,
    pub assessment_coverage_rate: f64,
    pub spec_approved_threads: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppliedLessonSummary {
    pub id: String,
    pub bot_id: Option<String>,
    pub polarity: String,
    pub category: String,
    pub lesson: String,
    pub applied_count: i64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedbackStats {
    pub total_lessons: usize,
    pub active_lessons: usize,
    pub positive_lessons: usize,
    pub negative_lessons: usize,
    pub positive_ratio: f64,
    pub active_lessons_per_bot: BTreeMap<String, usize>,
    pub most_applied_lessons: Vec<AppliedLessonSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegressionFinding {
    pub code: String,
    pub severity: String,
    pub entity_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectScoreBreakdown {
    pub project_id: String,
    pub project_name: String,
    pub threads: usize,
    pub total_decisions: usize,
    pub resolved_decisions: usize,
    pub decision_resolution_rate: f64,
    pub total_lessons: usize,
    pub positive_lessons: usize,
    pub negative_lessons: usize,
    pub positive_lesson_ratio: f64,
    pub regressions_count: usize,
    pub regressions: Vec<RegressionFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreReport {
    pub threads: ThreadStats,
    pub decisions: DecisionStats,
    pub workflow: WorkflowStats,
    pub feedback: FeedbackStats,
    pub regressions: Vec<RegressionFinding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_project: Vec<ProjectScoreBreakdown>,
}

fn discover_default_db_path() -> PathBuf {
    if let Ok(explicit) = env::var("CLANKERS_DB_PATH") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    if let Ok(data_dir) = env::var("CLANKERS_DATA_DIR") {
        let trimmed = data_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("clankers.db");
        }
    }

    let standard = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Clankers")
        .join("clankers.db");
    if standard.exists() {
        return standard;
    }

    let local = PathBuf::from("clankers.db");
    if local.exists() {
        return local;
    }

    standard
}

fn open_db_read_only(path: &Path) -> Result<Connection, String> {
    if !path.exists() {
        return Err(format!("SQLite database not found at {}", path.display()));
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("Failed to open SQLite read-only at {}: {e}", path.display()))?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(3000));
    Ok(conn)
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool, String> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1",
            [table],
            |r| r.get(0),
        )
        .ok();
    Ok(exists.is_some())
}

fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({})", table))
        .map_err(|e| format!("PRAGMA table_info({table}): {e}"))?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| format!("query columns({table}): {e}"))?
        .filter_map(Result::ok)
        .collect();
    Ok(cols)
}

fn anonymize_json_value(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(anonymize_text(&s)),
        Value::Array(items) => Value::Array(items.into_iter().map(anonymize_json_value).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, anonymize_json_value(v)))
                .collect(),
        ),
        other => other,
    }
}

fn maybe_anonymize(text: String, raw: bool) -> String {
    if raw {
        text
    } else {
        anonymize_text(&text)
    }
}

fn load_messages_by_thread(
    conn: &Connection,
    raw: bool,
) -> Result<HashMap<String, Vec<ExportedMessage>>, String> {
    let mut map: HashMap<String, Vec<ExportedMessage>> = HashMap::new();
    if !table_exists(conn, "thread_messages")? {
        return Ok(map);
    }

    let mut stmt = conn
        .prepare(
            "SELECT id, thread_id, sender_type, sender_bot_id, sender_name, content, reply_to_id, created_at
             FROM thread_messages
             ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(|e| format!("prepare thread_messages: {e}"))?;

    let rows = stmt
        .query_map([], |r| {
            let thread_id: String = r.get(1)?;
            let msg = ExportedMessage {
                id: r.get(0)?,
                sender_type: r.get(2)?,
                sender_bot_id: r.get(3)?,
                sender_name: maybe_anonymize(r.get::<_, String>(4)?, raw),
                content: maybe_anonymize(r.get::<_, String>(5)?, raw),
                reply_to_id: r.get(6)?,
                created_at: r.get(7)?,
            };
            Ok((thread_id, msg))
        })
        .map_err(|e| format!("query thread_messages: {e}"))?;

    for row in rows {
        let (thread_id, msg) = row.map_err(|e| format!("read thread_message row: {e}"))?;
        map.entry(thread_id).or_default().push(msg);
    }
    Ok(map)
}

fn load_decisions_by_thread(
    conn: &Connection,
    raw: bool,
) -> Result<HashMap<String, Vec<ExportedDecision>>, String> {
    let mut map: HashMap<String, Vec<ExportedDecision>> = HashMap::new();
    if !table_exists(conn, "thread_decisions")? {
        return Ok(map);
    }

    let cols = table_columns(conn, "thread_decisions")?;
    let category_expr = if cols.contains("category") {
        "COALESCE(category, 'product')"
    } else {
        "'product'"
    };
    let resolved_at_expr = if cols.contains("resolved_at") {
        "resolved_at"
    } else {
        "NULL"
    };

    let sql = format!(
        "SELECT id, thread_id, title, summary, status, resolution, {category_expr}, created_at, updated_at, {resolved_at_expr}
         FROM thread_decisions
         ORDER BY created_at ASC, rowid ASC"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("prepare thread_decisions: {e}"))?;

    let rows = stmt
        .query_map([], |r| {
            let thread_id: String = r.get(1)?;
            let dec = ExportedDecision {
                id: r.get(0)?,
                title: maybe_anonymize(r.get::<_, String>(2)?, raw),
                summary: maybe_anonymize(r.get::<_, String>(3)?, raw),
                status: r.get(4)?,
                resolution: maybe_anonymize(r.get::<_, String>(5)?, raw),
                category: r.get(6)?,
                created_at: r.get(7)?,
                updated_at: r.get(8)?,
                resolved_at: r.get(9)?,
            };
            Ok((thread_id, dec))
        })
        .map_err(|e| format!("query thread_decisions: {e}"))?;

    for row in rows {
        let (thread_id, dec) = row.map_err(|e| format!("read thread_decision row: {e}"))?;
        map.entry(thread_id).or_default().push(dec);
    }
    Ok(map)
}

fn load_projects(conn: &Connection) -> Result<Vec<ProjectMeta>, String> {
    if !table_exists(conn, "projects")? {
        return Ok(Vec::new());
    }
    let cols = table_columns(conn, "projects")?;
    let slug_expr = if cols.contains("slug") { "COALESCE(slug, '')" } else { "''" };
    let path_expr = if cols.contains("path") { "COALESCE(path, '')" } else { "''" };
    let sql = format!("SELECT id, name, {slug_expr}, {path_expr} FROM projects ORDER BY name ASC");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("prepare projects: {e}"))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ProjectMeta {
                id: r.get(0)?,
                name: r.get(1)?,
                slug: r.get(2)?,
                path: r.get(3)?,
            })
        })
        .map_err(|e| format!("query projects: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("read project row: {e}"))?);
    }
    Ok(out)
}

fn load_thread_projects(conn: &Connection) -> Result<HashMap<String, Vec<String>>, String> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    if !table_exists(conn, "thread_projects")? {
        return Ok(map);
    }
    let mut stmt = conn
        .prepare("SELECT thread_id, project_id FROM thread_projects ORDER BY rowid ASC")
        .map_err(|e| format!("prepare thread_projects: {e}"))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| format!("query thread_projects: {e}"))?;
    for r in rows {
        let (tid, pid) = r.map_err(|e| format!("read thread_project row: {e}"))?;
        map.entry(tid).or_default().push(pid);
    }
    Ok(map)
}

fn resolve_project_filter_id(projects: &[ProjectMeta], selector: &str) -> Result<String, String> {
    let q = selector.trim();
    if q.is_empty() {
        return Err("--project requires a non-empty id, name, or path".to_string());
    }
    let q_lower = q.to_ascii_lowercase();
    let q_path = q.trim_end_matches('/');
    if let Some(p) = projects.iter().find(|p| p.id == q) {
        return Ok(p.id.clone());
    }
    if let Some(p) = projects
        .iter()
        .find(|p| p.name.trim().eq_ignore_ascii_case(&q_lower) || p.slug.trim().eq_ignore_ascii_case(&q_lower))
    {
        return Ok(p.id.clone());
    }
    if let Some(p) = projects
        .iter()
        .find(|p| !p.path.is_empty() && p.path.trim_end_matches('/') == q_path)
    {
        return Ok(p.id.clone());
    }
    Ok(q.to_string())
}

fn filter_records_by_project(
    records: Vec<ExportRecord>,
    project_selector: &str,
    projects: &[ProjectMeta],
) -> Result<Vec<ExportRecord>, String> {
    let target_id = resolve_project_filter_id(projects, project_selector)?;
    let q_lower = project_selector.trim().to_ascii_lowercase();
    let mut matching_thread_ids: HashSet<String> = HashSet::new();
    let mut filtered = Vec::new();

    for rec in &records {
        if let ExportRecord::Thread { thread, .. } = rec {
            let matches = thread.project_ids.iter().any(|pid| pid == &target_id)
                || thread
                    .project_names
                    .iter()
                    .any(|name| name.trim().eq_ignore_ascii_case(&q_lower));
            if matches {
                matching_thread_ids.insert(thread.id.clone());
            }
        }
    }

    for rec in records {
        match rec {
            ExportRecord::Thread { ref thread, .. } => {
                if matching_thread_ids.contains(&thread.id) {
                    filtered.push(rec);
                }
            }
            ExportRecord::Lesson { ref lesson } => {
                let matches = lesson.project_id.as_deref() == Some(target_id.as_str())
                    || lesson
                        .source_thread_id
                        .as_deref()
                        .is_some_and(|tid| matching_thread_ids.contains(tid));
                if matches {
                    filtered.push(rec);
                }
            }
        }
    }

    Ok(filtered)
}

fn load_lessons(conn: &Connection, raw: bool) -> Result<Vec<BotLesson>, String> {
    if !table_exists(conn, "bot_lessons")? {
        return Ok(Vec::new());
    }

    let cols = table_columns(conn, "bot_lessons")?;
    let opt_col = |name: &str, fallback: &str| -> String {
        if cols.contains(name) {
            name.to_string()
        } else {
            fallback.to_string()
        }
    };

    let sql = format!(
        "SELECT id, {bot_id}, {project_id}, {polarity}, lesson, {category}, {source_message_id}, {source_thread_id}, {source_excerpt}, {enabled}, {applied_count}, {created_at}, {updated_at}
         FROM bot_lessons
         ORDER BY created_at ASC, rowid ASC",
        bot_id = opt_col("bot_id", "NULL"),
        project_id = opt_col("project_id", "NULL"),
        polarity = opt_col("polarity", "'negative'"),
        category = opt_col("category", "'general'"),
        source_message_id = opt_col("source_message_id", "NULL"),
        source_thread_id = opt_col("source_thread_id", "NULL"),
        source_excerpt = opt_col("source_excerpt", "''"),
        enabled = opt_col("enabled", "1"),
        applied_count = opt_col("applied_count", "0"),
        created_at = opt_col("created_at", "''"),
        updated_at = opt_col("updated_at", "''"),
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("prepare bot_lessons: {e}"))?;

    let rows = stmt
        .query_map([], |r| {
            let enabled_int: i64 = r.get(9)?;
            Ok(BotLesson {
                id: r.get(0)?,
                bot_id: r.get(1)?,
                project_id: r.get(2)?,
                polarity: r.get(3)?,
                lesson: maybe_anonymize(r.get::<_, String>(4)?, raw),
                category: r.get(5)?,
                source_message_id: r.get(6)?,
                source_thread_id: r.get(7)?,
                source_excerpt: maybe_anonymize(r.get::<_, String>(8)?, raw),
                enabled: enabled_int != 0,
                applied_count: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
            })
        })
        .map_err(|e| format!("query bot_lessons: {e}"))?;

    let mut lessons = Vec::new();
    for row in rows {
        lessons.push(row.map_err(|e| format!("read bot_lesson row: {e}"))?);
    }
    Ok(lessons)
}

pub fn load_records_from_sqlite(conn: &Connection, raw: bool) -> Result<Vec<ExportRecord>, String> {
    let mut records = Vec::new();
    let projects = load_projects(conn)?;
    let project_name_by_id: HashMap<String, String> = projects
        .iter()
        .map(|p| (p.id.clone(), maybe_anonymize(p.name.clone(), raw)))
        .collect();
    let mut projects_by_thread = load_thread_projects(conn)?;

    if table_exists(conn, "threads")? {
        let mut messages_by_thread = load_messages_by_thread(conn, raw)?;
        let mut decisions_by_thread = load_decisions_by_thread(conn, raw)?;

        let cols = table_columns(conn, "threads")?;
        let execution_mode_expr = if cols.contains("execution_mode") {
            "COALESCE(execution_mode, 'orchestrated')"
        } else {
            "'orchestrated'"
        };
        let parent_thread_expr = if cols.contains("parent_thread_id") {
            "parent_thread_id"
        } else {
            "NULL"
        };
        let workflow_expr = if cols.contains("workflow_json") {
            "workflow_json"
        } else {
            "NULL"
        };

        let sql = format!(
            "SELECT id, title, slug, topic, status, {execution_mode_expr}, {parent_thread_expr}, created_at, updated_at, last_message_at, {workflow_expr}
             FROM threads
             ORDER BY created_at ASC, rowid ASC"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| format!("prepare threads: {e}"))?;

        let rows = stmt
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let meta = ExportedThreadMeta {
                    id,
                    title: maybe_anonymize(r.get::<_, String>(1)?, raw),
                    slug: r.get(2)?,
                    topic: maybe_anonymize(r.get::<_, String>(3)?, raw),
                    status: r.get(4)?,
                    execution_mode: r.get(5)?,
                    parent_thread_id: r.get(6)?,
                    project_ids: Vec::new(),
                    project_names: Vec::new(),
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                    last_message_at: r.get(9)?,
                };
                let workflow_raw: Option<String> = r.get(10)?;
                Ok((meta, workflow_raw))
            })
            .map_err(|e| format!("query threads: {e}"))?;

        for row in rows {
            let (mut meta, workflow_raw) = row.map_err(|e| format!("read thread row: {e}"))?;
            let pids = projects_by_thread.remove(&meta.id).unwrap_or_default();
            let pnames: Vec<String> = pids
                .iter()
                .map(|pid| {
                    project_name_by_id
                        .get(pid)
                        .cloned()
                        .unwrap_or_else(|| pid.clone())
                })
                .collect();
            meta.project_ids = pids;
            meta.project_names = pnames;
            let assessment = extract_workflow_goal_assessment(workflow_raw.as_deref()).map(|val| {
                if raw {
                    val
                } else {
                    anonymize_json_value(val)
                }
            });
            let messages = messages_by_thread.remove(&meta.id).unwrap_or_default();
            let decisions = decisions_by_thread.remove(&meta.id).unwrap_or_default();
            records.push(ExportRecord::Thread {
                thread: meta,
                workflow_assessment: assessment,
                messages,
                decisions,
            });
        }
    }

    for lesson in load_lessons(conn, raw)? {
        records.push(ExportRecord::Lesson { lesson });
    }

    Ok(records)
}

pub fn write_records_jsonl<W: Write>(records: &[ExportRecord], mut writer: W) -> Result<(), String> {
    for record in records {
        serde_json::to_writer(&mut writer, record)
            .map_err(|e| format!("serialize JSONL record: {e}"))?;
        writer
            .write_all(b"\n")
            .map_err(|e| format!("write newline: {e}"))?;
    }
    writer.flush().map_err(|e| format!("flush output: {e}"))?;
    Ok(())
}

pub fn load_records_from_jsonl<R: BufRead>(reader: R) -> Result<Vec<ExportRecord>, String> {
    let mut records = Vec::new();
    for (idx, line_res) in reader.lines().enumerate() {
        let line = line_res.map_err(|e| format!("read line {}: {e}", idx + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rec: ExportRecord = serde_json::from_str(trimmed)
            .map_err(|e| format!("parse JSONL line {}: {e}", idx + 1))?;
        records.push(rec);
    }
    Ok(records)
}

fn is_malformed_decision_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.len() < 3 {
        return true;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return true;
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return true;
    }
    matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "tbd" | "n/a" | "na" | "none" | "null" | "untitled" | "todo" | "???"
    )
}

pub fn score_records(records: &[ExportRecord]) -> ScoreReport {
    let mut total_threads = 0usize;
    let mut total_messages = 0usize;
    let mut user_messages = 0usize;
    let mut bot_messages = 0usize;
    let mut system_messages = 0usize;
    let mut stage_counts: BTreeMap<String, usize> = BTreeMap::new();

    let mut total_decisions = 0usize;
    let mut open_decisions = 0usize;
    let mut resolved_decisions = 0usize;

    let mut threads_with_assessment = 0usize;
    let mut spec_approved_threads = 0usize;

    let mut lessons: Vec<&BotLesson> = Vec::new();
    let mut regressions: Vec<RegressionFinding> = Vec::new();

    for rec in records {
        match rec {
            ExportRecord::Thread {
                thread,
                workflow_assessment,
                messages,
                decisions,
            } => {
                total_threads += 1;
                total_messages += messages.len();
                for msg in messages {
                    match msg.sender_type.as_str() {
                        "user" => user_messages += 1,
                        "bot" => bot_messages += 1,
                        _ => system_messages += 1,
                    }
                }

                let stage = workflow_assessment
                    .as_ref()
                    .and_then(|v| v.get("stage"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("none")
                    .to_string();
                *stage_counts.entry(stage.clone()).or_insert(0) += 1;

                if let Some(wf) = workflow_assessment {
                    let has_assessment = wf
                        .get("has_assessment")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if has_assessment {
                        threads_with_assessment += 1;
                    }
                    if wf
                        .get("spec_approved")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        spec_approved_threads += 1;
                    }
                }

                if stage.eq_ignore_ascii_case("intake") && messages.len() > 4 {
                    regressions.push(RegressionFinding {
                        code: "stuck_in_intake".to_string(),
                        severity: "warning".to_string(),
                        entity_id: Some(thread.id.clone()),
                        message: format!(
                            "Thread '{}' ({}) is still in 'intake' with {} messages (> 4)",
                            thread.title,
                            thread.id,
                            messages.len()
                        ),
                    });
                }

                for dec in decisions {
                    total_decisions += 1;
                    if dec.status.eq_ignore_ascii_case("resolved") {
                        resolved_decisions += 1;
                    } else {
                        open_decisions += 1;
                    }
                    if is_malformed_decision_title(&dec.title) {
                        regressions.push(RegressionFinding {
                            code: "malformed_decision_title".to_string(),
                            severity: "error".to_string(),
                            entity_id: Some(dec.id.clone()),
                            message: format!(
                                "Decision {} in thread {} has empty or malformed title: {:?}",
                                dec.id, thread.id, dec.title
                            ),
                        });
                    }
                }
            }
            ExportRecord::Lesson { lesson } => {
                lessons.push(lesson);
            }
        }
    }

    let total_lessons = lessons.len();
    let mut active_lessons = 0usize;
    let mut positive_lessons = 0usize;
    let mut negative_lessons = 0usize;
    let mut active_lessons_per_bot: BTreeMap<String, usize> = BTreeMap::new();
    let mut active_lesson_keys: HashMap<(String, String, &'static str, String), String> =
        HashMap::new();

    for l in &lessons {
        let pol = normalize_polarity(&l.polarity);
        if pol == "positive" {
            positive_lessons += 1;
        } else {
            negative_lessons += 1;
        }

        if l.enabled {
            active_lessons += 1;
            let scope_key = l
                .bot_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("workspace")
                .to_string();
            *active_lessons_per_bot.entry(scope_key.clone()).or_insert(0) += 1;

            let norm_text = normalize_lesson_key(&l.lesson);
            if norm_text.is_empty() {
                regressions.push(RegressionFinding {
                    code: "empty_active_lesson".to_string(),
                    severity: "error".to_string(),
                    entity_id: Some(l.id.clone()),
                    message: format!("Active lesson {} has empty lesson text", l.id),
                });
            } else {
                let project_key = l
                    .project_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("")
                    .to_string();
                let dedupe_key = (scope_key.clone(), project_key, pol, norm_text);
                if let Some(first_id) = active_lesson_keys.get(&dedupe_key) {
                    regressions.push(RegressionFinding {
                        code: "duplicate_active_lesson".to_string(),
                        severity: "warning".to_string(),
                        entity_id: Some(l.id.clone()),
                        message: format!(
                            "Active lesson {} duplicates {} for scope '{}' ({})",
                            l.id, first_id, scope_key, pol
                        ),
                    });
                } else {
                    active_lesson_keys.insert(dedupe_key, l.id.clone());
                }
            }
        }
    }

    let mut ranked_lessons: Vec<&BotLesson> = lessons.clone();
    ranked_lessons.sort_by(|a, b| {
        b.applied_count
            .cmp(&a.applied_count)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    let most_applied_lessons = ranked_lessons
        .into_iter()
        .take(5)
        .map(|l| AppliedLessonSummary {
            id: l.id.clone(),
            bot_id: l.bot_id.clone(),
            polarity: normalize_polarity(&l.polarity).to_string(),
            category: l.category.clone(),
            lesson: l.lesson.clone(),
            applied_count: l.applied_count,
            enabled: l.enabled,
        })
        .collect();

    let avg_messages_per_thread = if total_threads == 0 {
        0.0
    } else {
        total_messages as f64 / total_threads as f64
    };
    let resolution_rate = if total_decisions == 0 {
        0.0
    } else {
        resolved_decisions as f64 / total_decisions as f64
    };
    let assessment_coverage_rate = if total_threads == 0 {
        0.0
    } else {
        threads_with_assessment as f64 / total_threads as f64
    };
    let positive_ratio = if total_lessons == 0 {
        0.0
    } else {
        positive_lessons as f64 / total_lessons as f64
    };

    ScoreReport {
        threads: ThreadStats {
            total_threads,
            total_messages,
            user_messages,
            bot_messages,
            system_messages,
            avg_messages_per_thread,
            stage_counts,
        },
        decisions: DecisionStats {
            total_decisions,
            open_decisions,
            resolved_decisions,
            resolution_rate,
        },
        workflow: WorkflowStats {
            threads_with_assessment,
            assessment_coverage_rate,
            spec_approved_threads,
        },
        feedback: FeedbackStats {
            total_lessons,
            active_lessons,
            positive_lessons,
            negative_lessons,
            positive_ratio,
            active_lessons_per_bot,
            most_applied_lessons,
        },
        regressions,
        by_project: Vec::new(),
    }
}

pub fn score_records_by_project(
    records: &[ExportRecord],
    known_projects: &[ProjectMeta],
) -> Vec<ProjectScoreBreakdown> {
    let mut name_map: HashMap<String, String> = known_projects
        .iter()
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();
    let mut buckets: BTreeMap<String, Vec<ExportRecord>> = BTreeMap::new();
    let mut thread_projects: HashMap<String, Vec<String>> = HashMap::new();

    for rec in records {
        if let ExportRecord::Thread { thread, .. } = rec {
            for (pid, pname) in thread.project_ids.iter().zip(thread.project_names.iter()) {
                name_map.entry(pid.clone()).or_insert_with(|| pname.clone());
            }
            if thread.project_ids.is_empty() {
                buckets
                    .entry("__unassigned__".to_string())
                    .or_default()
                    .push(rec.clone());
            } else {
                thread_projects.insert(thread.id.clone(), thread.project_ids.clone());
                for pid in &thread.project_ids {
                    buckets.entry(pid.clone()).or_default().push(rec.clone());
                }
            }
        }
    }

    for rec in records {
        if let ExportRecord::Lesson { lesson } = rec {
            let mut target_pids: Vec<String> = Vec::new();
            if let Some(ref pid) = lesson.project_id {
                if !pid.trim().is_empty() {
                    target_pids.push(pid.clone());
                }
            } else if let Some(ref tid) = lesson.source_thread_id {
                if let Some(pids) = thread_projects.get(tid) {
                    target_pids.extend(pids.iter().cloned());
                }
            }
            if target_pids.is_empty() {
                buckets
                    .entry("__unassigned__".to_string())
                    .or_default()
                    .push(rec.clone());
            } else {
                for pid in target_pids {
                    buckets.entry(pid).or_default().push(rec.clone());
                }
            }
        }
    }

    let mut out = Vec::new();
    for (pid, sub_records) in buckets {
        let sub = score_records(&sub_records);
        let project_name = if pid == "__unassigned__" {
            "(Unassigned / Workspace-wide)".to_string()
        } else {
            name_map.get(&pid).cloned().unwrap_or_else(|| pid.clone())
        };
        out.push(ProjectScoreBreakdown {
            project_id: pid,
            project_name,
            threads: sub.threads.total_threads,
            total_decisions: sub.decisions.total_decisions,
            resolved_decisions: sub.decisions.resolved_decisions,
            decision_resolution_rate: sub.decisions.resolution_rate,
            total_lessons: sub.feedback.total_lessons,
            positive_lessons: sub.feedback.positive_lessons,
            negative_lessons: sub.feedback.negative_lessons,
            positive_lesson_ratio: sub.feedback.positive_ratio,
            regressions_count: sub.regressions.len(),
            regressions: sub.regressions,
        });
    }
    out.sort_by(|a, b| a.project_name.to_lowercase().cmp(&b.project_name.to_lowercase()));
    out
}

fn format_human_report(report: &ScoreReport) -> String {
    let mut out = String::new();
    out.push_str("=== Clankers Eval Score Report ===\n\n");

    out.push_str("Threads & Messages\n");
    out.push_str(&format!(
        "  Threads: {}  |  Messages: {} (user: {}, bot: {}, system: {})  |  Avg msgs/thread: {:.2}\n",
        report.threads.total_threads,
        report.threads.total_messages,
        report.threads.user_messages,
        report.threads.bot_messages,
        report.threads.system_messages,
        report.threads.avg_messages_per_thread
    ));
    if !report.threads.stage_counts.is_empty() {
        let stages: Vec<String> = report
            .threads
            .stage_counts
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        out.push_str(&format!("  Stages: {}\n", stages.join(", ")));
    }

    out.push_str("\nDecisions\n");
    out.push_str(&format!(
        "  Total: {}  |  Open: {}  |  Resolved: {}  |  Resolution rate: {:.1}%\n",
        report.decisions.total_decisions,
        report.decisions.open_decisions,
        report.decisions.resolved_decisions,
        report.decisions.resolution_rate * 100.0
    ));

    out.push_str("\nWorkflow Assessment Coverage\n");
    out.push_str(&format!(
        "  Threads with valid assessment: {}/{} ({:.1}%)  |  Specs approved: {}\n",
        report.workflow.threads_with_assessment,
        report.threads.total_threads,
        report.workflow.assessment_coverage_rate * 100.0,
        report.workflow.spec_approved_threads
    ));

    out.push_str("\nSelf-Learning Feedback (bot_lessons)\n");
    out.push_str(&format!(
        "  Total: {} (active: {})  |  Positive: {}  |  Negative: {}  |  Positive ratio: {:.1}%\n",
        report.feedback.total_lessons,
        report.feedback.active_lessons,
        report.feedback.positive_lessons,
        report.feedback.negative_lessons,
        report.feedback.positive_ratio * 100.0
    ));
    if !report.feedback.active_lessons_per_bot.is_empty() {
        let per_bot: Vec<String> = report
            .feedback
            .active_lessons_per_bot
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        out.push_str(&format!("  Active rules per bot: {}\n", per_bot.join(", ")));
    }
    if !report.feedback.most_applied_lessons.is_empty() {
        out.push_str("  Most-applied lessons:\n");
        for l in &report.feedback.most_applied_lessons {
            let scope = l.bot_id.as_deref().unwrap_or("workspace");
            let tag = if l.polarity == "positive" { "+" } else { "-" };
            let state = if l.enabled { "" } else { " [disabled]" };
            out.push_str(&format!(
                "    - ({}x) [{}|{}|{}] {}{}\n",
                l.applied_count, tag, scope, l.category, l.lesson, state
            ));
        }
    }

    out.push_str("\nRegression Checks\n");
    if report.regressions.is_empty() {
        out.push_str("  PASS (0 regressions found)\n");
    } else {
        out.push_str(&format!(
            "  FOUND {} issue(s):\n",
            report.regressions.len()
        ));
        for f in &report.regressions {
            out.push_str(&format!(
                "    - [{}|{}] {}\n",
                f.severity.to_uppercase(),
                f.code,
                f.message
            ));
        }
    }

    if !report.by_project.is_empty() {
        out.push_str("\nPer-Project Breakdown\n");
        for p in &report.by_project {
            out.push_str(&format!(
                "  - {} [{}]: threads={}, decisions={}/{} ({:.1}%), lessons=+{} / -{} ({:.1}% pos), regressions={}\n",
                p.project_name,
                p.project_id,
                p.threads,
                p.resolved_decisions,
                p.total_decisions,
                p.decision_resolution_rate * 100.0,
                p.positive_lessons,
                p.negative_lessons,
                p.positive_lesson_ratio * 100.0,
                p.regressions_count
            ));
        }
    }

    out
}

fn print_usage() {
    eprint!(
        concat!(
            "clankers_eval — Pure-Rust Clankers transcript export & eval CLI\n",
            "\n",
            "USAGE:\n",
            "  clankers_eval export [--db <path>] [--out <path>] [--project <id|name|path>] [--raw]\n",
            "  clankers_eval score  [--db <path>] [--input <jsonl>] [--project <id|name|path>] [--by-project] [--json] [--strict]\n",
            "\n",
            "OPTIONS:\n",
            "  --db <path>                 Path to SQLite database (default: $CLANKERS_DB_PATH or standard data dir)\n",
            "  --out <path>                Write JSONL output to file instead of stdout (export)\n",
            "  --raw                       Skip anonymization during export (export)\n",
            "  --input <jsonl>             Score an exported JSONL file, or '-' for stdin (score)\n",
            "  --project <id|name|path>    Filter threads & lessons to a single project/workspace\n",
            "  --by-project                Include per-project scorecard breakdown (score)\n",
            "  --json                      Emit score report as pretty JSON (score)\n",
            "  --strict                    Exit with code 1 if any regressions are detected (score)\n",
            "  -h, --help                  Show this help message\n",
        )
    );
}

fn run_export(args: &[String]) -> Result<ExitCode, String> {
    let mut db_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut project_filter: Option<String> = None;
    let mut raw = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(ExitCode::SUCCESS);
            }
            "--db" => {
                i += 1;
                let val = args.get(i).ok_or("--db requires a path argument")?;
                db_path = Some(PathBuf::from(val));
            }
            "--out" => {
                i += 1;
                let val = args.get(i).ok_or("--out requires a path argument")?;
                out_path = Some(PathBuf::from(val));
            }
            "--project" => {
                i += 1;
                let val = args.get(i).ok_or("--project requires an id, name, or path argument")?;
                project_filter = Some(val.clone());
            }
            "--raw" => {
                raw = true;
            }
            other => {
                return Err(format!("Unknown export flag: {other}"));
            }
        }
        i += 1;
    }

    let resolved_db = db_path.unwrap_or_else(discover_default_db_path);
    let conn = open_db_read_only(&resolved_db)?;
    let projects = load_projects(&conn)?;
    let mut records = load_records_from_sqlite(&conn, raw)?;
    if let Some(ref sel) = project_filter {
        records = filter_records_by_project(records, sel, &projects)?;
    }

    let mut thread_count = 0usize;
    let mut message_count = 0usize;
    let mut decision_count = 0usize;
    let mut lesson_count = 0usize;
    for rec in &records {
        match rec {
            ExportRecord::Thread {
                messages,
                decisions,
                ..
            } => {
                thread_count += 1;
                message_count += messages.len();
                decision_count += decisions.len();
            }
            ExportRecord::Lesson { .. } => {
                lesson_count += 1;
            }
        }
    }

    let dest_label = if let Some(path) = &out_path {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("create output dir {}: {e}", parent.display()))?;
            }
        }
        let file =
            File::create(path).map_err(|e| format!("create output {}: {e}", path.display()))?;
        write_records_jsonl(&records, BufWriter::new(file))?;
        path.display().to_string()
    } else {
        let stdout = io::stdout();
        write_records_jsonl(&records, BufWriter::new(stdout.lock()))?;
        "stdout".to_string()
    };

    let mode = if raw { "raw" } else { "anonymized" };
    eprintln!(
        "Exported {thread_count} thread(s) ({message_count} message(s), {decision_count} decision(s)) and {lesson_count} lesson(s) [{mode}] from {} -> {dest_label}",
        resolved_db.display()
    );

    Ok(ExitCode::SUCCESS)
}

fn run_score(args: &[String]) -> Result<ExitCode, String> {
    let mut db_path: Option<PathBuf> = None;
    let mut input_path: Option<PathBuf> = None;
    let mut project_filter: Option<String> = None;
    let mut by_project = false;
    let mut as_json = false;
    let mut strict = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(ExitCode::SUCCESS);
            }
            "--db" => {
                i += 1;
                let val = args.get(i).ok_or("--db requires a path argument")?;
                db_path = Some(PathBuf::from(val));
            }
            "--input" => {
                i += 1;
                let val = args.get(i).ok_or("--input requires a path argument")?;
                input_path = Some(PathBuf::from(val));
            }
            "--project" => {
                i += 1;
                let val = args.get(i).ok_or("--project requires an id, name, or path argument")?;
                project_filter = Some(val.clone());
            }
            "--by-project" => {
                by_project = true;
            }
            "--json" => {
                as_json = true;
            }
            "--strict" => {
                strict = true;
            }
            other => {
                return Err(format!("Unknown score flag: {other}"));
            }
        }
        i += 1;
    }

    if db_path.is_some() && input_path.is_some() {
        return Err("Specify either --db or --input, not both".to_string());
    }

    let mut known_projects: Vec<ProjectMeta> = Vec::new();
    let mut records = if let Some(path) = input_path {
        if path.as_os_str() == "-" {
            let stdin = io::stdin();
            load_records_from_jsonl(BufReader::new(stdin.lock()))?
        } else {
            let file =
                File::open(&path).map_err(|e| format!("open input {}: {e}", path.display()))?;
            load_records_from_jsonl(BufReader::new(file))?
        }
    } else {
        let resolved_db = db_path.unwrap_or_else(discover_default_db_path);
        let conn = open_db_read_only(&resolved_db)?;
        known_projects = load_projects(&conn)?;
        load_records_from_sqlite(&conn, true)?
    };

    if let Some(ref sel) = project_filter {
        records = filter_records_by_project(records, sel, &known_projects)?;
    }

    let mut report = score_records(&records);
    if by_project {
        report.by_project = score_records_by_project(&records, &known_projects);
    }
    if as_json {
        let rendered = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("serialize score JSON: {e}"))?;
        println!("{rendered}");
    } else {
        print!("{}", format_human_report(&report));
    }

    if strict && !report.regressions.is_empty() {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print_usage();
        return ExitCode::SUCCESS;
    }

    let res = match args[0].as_str() {
        "export" => run_export(&args[1..]),
        "score" => run_score(&args[1..]),
        other => Err(format!(
            "Unknown subcommand '{other}'. Expected 'export' or 'score'."
        )),
    };

    match res {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use feedback::{format_lessons_for_system_prompt, BOT_LESSONS_SCHEMA_SQL, MAX_PROMPT_LESSONS_CHARS};
    use rusqlite::params;
    use std::io::Cursor;

    fn make_lesson(
        id: &str,
        bot_id: Option<&str>,
        polarity: &str,
        lesson: &str,
        category: &str,
        enabled: bool,
        applied_count: i64,
    ) -> BotLesson {
        BotLesson {
            id: id.to_string(),
            bot_id: bot_id.map(str::to_string),
            project_id: None,
            polarity: polarity.to_string(),
            lesson: lesson.to_string(),
            category: category.to_string(),
            source_message_id: Some(format!("msg-{id}")),
            source_thread_id: Some("thr-1".to_string()),
            source_excerpt: "sample excerpt".to_string(),
            enabled,
            applied_count,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-02T00:00:00Z".to_string(),
        }
    }

    fn setup_minimal_threads_db(with_lessons_table: bool) -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory sqlite");
        conn.execute_batch(
            "
            CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                slug TEXT NOT NULL,
                topic TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'active',
                execution_mode TEXT NOT NULL DEFAULT 'orchestrated',
                parent_thread_id TEXT,
                workflow_json TEXT,
                last_message_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE thread_messages (
                id TEXT PRIMARY KEY,
                thread_id TEXT NOT NULL,
                sender_type TEXT NOT NULL,
                sender_bot_id TEXT,
                sender_name TEXT NOT NULL,
                content TEXT NOT NULL,
                reply_to_id TEXT,
                created_at TEXT NOT NULL
            );
            CREATE TABLE thread_decisions (
                id TEXT PRIMARY KEY,
                thread_id TEXT NOT NULL,
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'open',
                resolution TEXT NOT NULL DEFAULT '',
                category TEXT NOT NULL DEFAULT 'product',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                resolved_at TEXT
            );
            ",
        )
        .expect("create base schema");

        if with_lessons_table {
            conn.execute_batch(BOT_LESSONS_SCHEMA_SQL)
                .expect("create bot_lessons schema");
        }
        conn
    }

    #[test]
    fn test_anonymize_text_redacts_pii_and_tokens() {
        let raw = "Contact alice.dev+ops@example.com from /Users/alice/projects/app or /home/bob/work. \
                   Auth: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload.sig \
                   keys: sk-proj-abcd1234efgh5678, AIzaSyD-1234567890abcdef, ghp_1234567890abcdef, gho_abcdef12345678. \
                   Host 192.168.1.42:8080 and 10.0.0.5. Keep @Tech Lead, v1.2.3.4, 1.2.3.4.5, and café!";
        let anon = anonymize_text(raw);

        assert!(!anon.contains("alice.dev+ops@example.com"), "email leaked: {anon}");
        assert!(anon.contains("[REDACTED_EMAIL]"));

        assert!(!anon.contains("/Users/alice"), "macOS user leaked: {anon}");
        assert!(anon.contains("/Users/[REDACTED_USER]/projects/app"));
        assert!(!anon.contains("/home/bob"), "Linux user leaked: {anon}");
        assert!(anon.contains("/home/[REDACTED_USER]/work"));

        assert!(!anon.contains("eyJhbGciOi"), "Bearer token leaked: {anon}");
        assert!(anon.contains("Bearer [REDACTED_TOKEN]"));
        assert!(!anon.contains("sk-proj-abcd"), "sk token leaked: {anon}");
        assert!(!anon.contains("AIzaSyD-1234"), "AIza token leaked: {anon}");
        assert!(!anon.contains("ghp_12345678"), "ghp token leaked: {anon}");
        assert!(!anon.contains("gho_abcdef12"), "gho token leaked: {anon}");

        assert!(!anon.contains("192.168.1.42"), "IPv4 leaked: {anon}");
        assert!(!anon.contains("10.0.0.5"), "IPv4 leaked: {anon}");
        assert!(anon.contains("[REDACTED_IP]:8080"));
        assert!(anon.contains("and [REDACTED_IP]."));

        // Non-PII stays intact
        assert!(anon.contains("@Tech Lead"));
        assert!(anon.contains("v1.2.3.4"));
        assert!(anon.contains("1.2.3.4.5"));
        assert!(anon.contains("café!"));

        // Idempotent on already-anonymized output
        assert_eq!(anonymize_text(&anon), anon);
    }

    #[test]
    fn test_format_lessons_for_system_prompt() {
        // Empty or all disabled -> None
        assert_eq!(format_lessons_for_system_prompt(&[], 10), None);
        let disabled_only = vec![make_lesson("l0", None, "negative", "Skip prose", "style", false, 0)];
        assert_eq!(format_lessons_for_system_prompt(&disabled_only, 10), None);

        let lessons = vec![
            make_lesson("l1", Some("bot-builder"), "positive", "Always run cargo test before handing off.", "verification", true, 5),
            make_lesson("l2", Some("bot-builder"), "negative", "Do not modify Cargo.toml unless asked.", "scope", true, 3),
            make_lesson("l3", Some("bot-builder"), "negative", "  do not modify cargo.toml unless asked.  ", "scope", true, 1), // duplicate
            make_lesson("l4", None, "positive", "Keep answers concise.", "general", true, 2),
            make_lesson("l5", None, "negative", "Ignored disabled lesson.", "general", false, 9),
        ];

        let block = format_lessons_for_system_prompt(&lessons, 10).expect("formatted block");
        assert!(block.starts_with("Learned preferences & corrections from past user feedback:"));
        assert!(block.contains("[DO / Reinforce]"));
        assert!(block.contains("- [verification] Always run cargo test before handing off."));
        assert!(block.contains("- Keep answers concise."));
        assert!(block.contains("[AVOID / Fix]"));
        assert!(block.contains("- [scope] Do not modify Cargo.toml unless asked."));
        assert!(!block.contains("Ignored disabled lesson"));
        assert_eq!(block.matches("Cargo.toml").count(), 1, "duplicate should be deduped");

        // Respects max_lessons cap
        let capped = format_lessons_for_system_prompt(&lessons, 1).expect("capped block");
        assert!(capped.contains("Always run cargo test"));
        assert!(!capped.contains("[AVOID / Fix]"));

        // Respects total length budget against prompt bloat
        let huge_lessons: Vec<BotLesson> = (0..40)
            .map(|idx| {
                make_lesson(
                    &format!("big-{idx}"),
                    None,
                    if idx % 2 == 0 { "positive" } else { "negative" },
                    &format!("Rule #{idx}: {}", "x".repeat(400)),
                    "style",
                    true,
                    1,
                )
            })
            .collect();
        let bounded = format_lessons_for_system_prompt(&huge_lessons, 40).expect("bounded block");
        assert!(
            bounded.chars().count() <= MAX_PROMPT_LESSONS_CHARS,
            "prompt exceeded cap: {} > {}",
            bounded.chars().count(),
            MAX_PROMPT_LESSONS_CHARS
        );
    }

    #[test]
    fn test_extract_workflow_goal_assessment() {
        assert!(extract_workflow_goal_assessment(None).is_none());
        assert!(extract_workflow_goal_assessment(Some("")).is_none());
        assert!(extract_workflow_goal_assessment(Some("not-json")).is_none());
        assert!(extract_workflow_goal_assessment(Some("{}")).is_none());

        let wf_json = r###"{
            "stage": "implementing",
            "goal": "Ship eval CLI",
            "difficulty": "moderate",
            "risk": "low",
            "needs_grill": false,
            "rationale": "Clear standalone deliverables",
            "recommended_bot_ids": ["bot-builder", "bot-qa"],
            "team_applied": true,
            "spec_markdown": "## Spec\nBuild CLI",
            "spec_approved_at": "2026-01-02T10:00:00Z",
            "goal_version": 2
        }"###;
        let parsed = extract_workflow_goal_assessment(Some(wf_json)).expect("parsed assessment");
        assert_eq!(parsed["stage"], "implementing");
        assert_eq!(parsed["difficulty"], "moderate");
        assert_eq!(parsed["risk"], "low");
        assert_eq!(parsed["recommended_bot_count"], 2);
        assert_eq!(parsed["has_assessment"], true);
        assert_eq!(parsed["has_spec"], true);
        assert_eq!(parsed["spec_approved"], true);
        assert_eq!(parsed["goal_version"], 2);
    }

    #[test]
    fn test_export_in_memory_sqlite_without_bot_lessons_table() {
        let conn = setup_minimal_threads_db(false);
        conn.execute(
            "INSERT INTO threads (id, title, slug, topic, status, workflow_json, last_message_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'active', ?5, '2026-01-01T00:10:00Z', '2026-01-01T00:00:00Z', '2026-01-01T00:10:00Z')",
            params![
                "thr-1",
                "Debug /Users/leon/secret",
                "debug-secret",
                "Email leon@example.com",
                r#"{"stage":"spec_review","goal":"Audit /Users/leon/app","difficulty":"simple","risk":"low"}"#
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, content, created_at)
             VALUES ('m1', 'thr-1', 'user', NULL, 'leon@example.com', 'Check token sk-live-1234567890ab on 10.1.2.3', '2026-01-01T00:01:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO thread_decisions (id, thread_id, title, summary, status, resolution, category, created_at, updated_at, resolved_at)
             VALUES ('d1', 'thr-1', 'Use read-only SQLite', 'Avoid locks for /Users/leon', 'resolved', 'Open with READ_ONLY', 'technical', '2026-01-01T00:02:00Z', '2026-01-01T00:05:00Z', '2026-01-01T00:05:00Z')",
            [],
        )
        .unwrap();

        // Anonymized export without bot_lessons table succeeds cleanly
        let records = load_records_from_sqlite(&conn, false).expect("export anonymized");
        assert_eq!(records.len(), 1);

        let mut buf = Vec::new();
        write_records_jsonl(&records, &mut buf).expect("write jsonl");
        let jsonl = String::from_utf8(buf).unwrap();
        assert!(!jsonl.contains("/Users/leon"));
        assert!(!jsonl.contains("leon@example.com"));
        assert!(!jsonl.contains("sk-live-1234567890ab"));
        assert!(!jsonl.contains("10.1.2.3"));
        assert!(jsonl.contains("[REDACTED_USER]"));
        assert!(jsonl.contains("[REDACTED_EMAIL]"));
        assert!(jsonl.contains("[REDACTED_TOKEN]"));
        assert!(jsonl.contains("[REDACTED_IP]"));

        // Raw export preserves original strings
        let raw_records = load_records_from_sqlite(&conn, true).expect("export raw");
        let mut raw_buf = Vec::new();
        write_records_jsonl(&raw_records, &mut raw_buf).unwrap();
        let raw_jsonl = String::from_utf8(raw_buf).unwrap();
        assert!(raw_jsonl.contains("/Users/leon"));
        assert!(raw_jsonl.contains("sk-live-1234567890ab"));
    }

    #[test]
    fn test_export_with_bot_lessons_and_score_roundtrip() {
        let conn = setup_minimal_threads_db(true);

        conn.execute(
            "INSERT INTO threads (id, title, slug, topic, status, workflow_json, last_message_at, created_at, updated_at)
             VALUES ('t1', 'Ship CLI', 'ship-cli', 'Eval', 'active', ?1, '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z')",
            params![r#"{"stage":"done","goal":"Ship CLI","difficulty":"simple","risk":"low","spec_approved_at":"2026-01-01T12:00:00Z"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO threads (id, title, slug, topic, status, workflow_json, last_message_at, created_at, updated_at)
             VALUES ('t2', 'Explore Idea', 'explore-idea', 'Draft', 'active', NULL, '2026-01-02T00:00:00Z', '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z')",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, content, created_at)
             VALUES ('m1', 't1', 'user', NULL, 'User', 'Build eval CLI', '2026-01-01T00:01:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO thread_messages (id, thread_id, sender_type, sender_bot_id, sender_name, content, created_at)
             VALUES ('m2', 't1', 'bot', 'bot-builder', 'Builder', 'Done!', '2026-01-01T00:02:00Z')",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO thread_decisions (id, thread_id, title, summary, status, resolution, category, created_at, updated_at, resolved_at)
             VALUES ('d1', 't1', 'Use JSONL export format', '', 'resolved', 'JSONL chosen', 'technical', '2026-01-01T00:01:00Z', '2026-01-01T00:02:00Z', '2026-01-01T00:02:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO thread_decisions (id, thread_id, title, summary, status, resolution, category, created_at, updated_at, resolved_at)
             VALUES ('d2', 't2', 'Pick benchmark dataset', '', 'open', '', 'product', '2026-01-01T00:03:00Z', '2026-01-01T00:03:00Z', NULL)",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO bot_lessons (id, bot_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
             VALUES ('l1', 'bot-builder', 'positive', 'Include unit tests with every CLI change', 'testing', 1, 7, '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_lessons (id, bot_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
             VALUES ('l2', NULL, 'negative', 'Avoid adding unnecessary crate dependencies', 'deps', 1, 4, '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_lessons (id, bot_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
             VALUES ('l3', 'bot-builder', 'positive', 'Prefer read-only DB flags for analytics', 'safety', 0, 1, '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z')",
            [],
        )
        .unwrap();

        let records = load_records_from_sqlite(&conn, false).expect("load sqlite");
        assert_eq!(records.len(), 5); // 2 threads + 3 lessons

        let mut jsonl_bytes = Vec::new();
        write_records_jsonl(&records, &mut jsonl_bytes).expect("write jsonl");
        let parsed = load_records_from_jsonl(Cursor::new(&jsonl_bytes)).expect("read jsonl");
        assert_eq!(parsed.len(), 5);

        let report = score_records(&parsed);
        assert_eq!(report.threads.total_threads, 2);
        assert_eq!(report.threads.total_messages, 2);
        assert_eq!(report.threads.user_messages, 1);
        assert_eq!(report.threads.bot_messages, 1);
        assert_eq!(report.decisions.total_decisions, 2);
        assert_eq!(report.decisions.open_decisions, 1);
        assert_eq!(report.decisions.resolved_decisions, 1);
        assert!((report.decisions.resolution_rate - 0.5).abs() < 1e-6);

        assert_eq!(report.workflow.threads_with_assessment, 1);
        assert!((report.workflow.assessment_coverage_rate - 0.5).abs() < 1e-6);
        assert_eq!(report.workflow.spec_approved_threads, 1);

        assert_eq!(report.feedback.total_lessons, 3);
        assert_eq!(report.feedback.active_lessons, 2);
        assert_eq!(report.feedback.positive_lessons, 2);
        assert_eq!(report.feedback.negative_lessons, 1);
        assert!((report.feedback.positive_ratio - (2.0 / 3.0)).abs() < 1e-6);
        assert_eq!(report.feedback.active_lessons_per_bot.get("bot-builder"), Some(&1));
        assert_eq!(report.feedback.active_lessons_per_bot.get("workspace"), Some(&1));
        assert_eq!(report.feedback.most_applied_lessons[0].id, "l1");
        assert_eq!(report.feedback.most_applied_lessons[0].applied_count, 7);
        assert!(report.regressions.is_empty(), "expected no regressions: {:?}", report.regressions);
    }

    #[test]
    fn test_score_regression_checks() {
        let stuck_messages: Vec<ExportedMessage> = (0..5)
            .map(|i| ExportedMessage {
                id: format!("m-{i}"),
                sender_type: if i % 2 == 0 { "user" } else { "bot" }.to_string(),
                sender_bot_id: None,
                sender_name: "Sender".to_string(),
                content: format!("Turn {i}"),
                reply_to_id: None,
                created_at: format!("2026-01-01T00:0{i}:00Z"),
            })
            .collect();

        let records = vec![
            ExportRecord::Thread {
                thread: ExportedThreadMeta {
                    id: "t-stuck".to_string(),
                    title: "Stuck thread".to_string(),
                    slug: "stuck".to_string(),
                    topic: String::new(),
                    status: "active".to_string(),
                    execution_mode: "orchestrated".to_string(),
                    parent_thread_id: None,
                    project_ids: Vec::new(),
                    project_names: Vec::new(),
                    created_at: "2026-01-01T00:00:00Z".to_string(),
                    updated_at: "2026-01-01T00:05:00Z".to_string(),
                    last_message_at: "2026-01-01T00:05:00Z".to_string(),
                },
                workflow_assessment: extract_workflow_goal_assessment(Some(
                    r#"{"stage":"intake","goal":"Still clarifying"}"#,
                )),
                messages: stuck_messages,
                decisions: vec![
                    ExportedDecision {
                        id: "d-empty".to_string(),
                        title: "   ".to_string(),
                        summary: String::new(),
                        status: "open".to_string(),
                        resolution: String::new(),
                        category: "product".to_string(),
                        created_at: "2026-01-01T00:01:00Z".to_string(),
                        updated_at: "2026-01-01T00:01:00Z".to_string(),
                        resolved_at: None,
                    },
                    ExportedDecision {
                        id: "d-tbd".to_string(),
                        title: "TBD".to_string(),
                        summary: String::new(),
                        status: "open".to_string(),
                        resolution: String::new(),
                        category: "product".to_string(),
                        created_at: "2026-01-01T00:02:00Z".to_string(),
                        updated_at: "2026-01-01T00:02:00Z".to_string(),
                        resolved_at: None,
                    },
                ],
            },
            ExportRecord::Lesson {
                lesson: make_lesson("l-a", Some("bot-1"), "negative", "Be concise", "style", true, 2),
            },
            ExportRecord::Lesson {
                lesson: make_lesson("l-b", Some("bot-1"), "negative", "  be   concise ", "style", true, 1),
            },
        ];

        let report = score_records(&records);
        let codes: Vec<&str> = report.regressions.iter().map(|r| r.code.as_str()).collect();
        assert!(codes.contains(&"stuck_in_intake"), "missing stuck_in_intake: {codes:?}");
        assert_eq!(
            codes.iter().filter(|&&c| c == "malformed_decision_title").count(),
            2,
            "expected 2 malformed decision titles: {codes:?}"
        );
        assert!(
            codes.contains(&"duplicate_active_lesson"),
            "missing duplicate_active_lesson: {codes:?}"
        );

        let rendered = format_human_report(&report);
        assert!(rendered.contains("FOUND 4 issue(s):"));
    }

    #[test]
    fn test_project_filtering_and_by_project_breakdown() {
        let conn = setup_minimal_threads_db(true);
        conn.execute_batch(
            "
            CREATE TABLE projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                slug TEXT NOT NULL,
                path TEXT NOT NULL
            );
            CREATE TABLE thread_projects (
                thread_id TEXT NOT NULL,
                project_id TEXT NOT NULL
            );
            ",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO projects (id, name, slug, path) VALUES ('proj-a', 'Alpha', 'alpha', '/tmp/alpha')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO projects (id, name, slug, path) VALUES ('proj-b', 'Beta', 'beta', '/tmp/beta')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO threads (id, title, slug, topic, status, execution_mode, last_message_at, created_at, updated_at)
             VALUES ('t-a', 'Alpha Thread', 'alpha-t', '', 'active', 'orchestrated', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO threads (id, title, slug, topic, status, execution_mode, last_message_at, created_at, updated_at)
             VALUES ('t-b', 'Beta Thread', 'beta-t', '', 'active', 'orchestrated', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO thread_projects (thread_id, project_id) VALUES ('t-a', 'proj-a')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO thread_projects (thread_id, project_id) VALUES ('t-b', 'proj-b')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO thread_decisions (id, thread_id, title, summary, status, resolution, category, created_at, updated_at, resolved_at)
             VALUES ('d-a', 't-a', 'Use Bun', 'Fast runtime', 'resolved', 'Yes', 'technical', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', '2026-01-01T00:01:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_lessons (id, bot_id, project_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
             VALUES ('l-a', NULL, 'proj-a', 'positive', 'Use Bun in Alpha', 'tooling', 1, 2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_lessons (id, bot_id, project_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
             VALUES ('l-b', NULL, 'proj-b', 'negative', 'Avoid v1 in Beta', 'api', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        // Identical active lesson text across two distinct projects must NOT flag duplicate_active_lesson
        conn.execute(
            "INSERT INTO bot_lessons (id, bot_id, project_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
             VALUES ('l-shared-a', NULL, 'proj-a', 'positive', 'Run smoke tests before handoff', 'qa', 1, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_lessons (id, bot_id, project_id, polarity, lesson, category, enabled, applied_count, created_at, updated_at)
             VALUES ('l-shared-b', NULL, 'proj-b', 'positive', 'Run smoke tests before handoff', 'qa', 1, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();

        let projects = load_projects(&conn).unwrap();
        let all_records = load_records_from_sqlite(&conn, true).unwrap();

        // Filter by project name "Alpha"
        let alpha_records = filter_records_by_project(all_records.clone(), "Alpha", &projects).unwrap();
        let alpha_report = score_records(&alpha_records);
        assert_eq!(alpha_report.threads.total_threads, 1);
        assert_eq!(alpha_report.decisions.resolved_decisions, 1);
        assert_eq!(alpha_report.feedback.positive_lessons, 2);
        assert_eq!(alpha_report.feedback.negative_lessons, 0);

        // Filter by path "/tmp/beta"
        let beta_records = filter_records_by_project(all_records.clone(), "/tmp/beta", &projects).unwrap();
        let beta_report = score_records(&beta_records);
        assert_eq!(beta_report.threads.total_threads, 1);
        assert_eq!(beta_report.feedback.negative_lessons, 1);
        assert_eq!(beta_report.feedback.positive_lessons, 1);

        // Per-project breakdown & zero false-positive duplicate_active_lesson across projects
        let mut full = score_records(&all_records);
        assert!(
            full.regressions.is_empty(),
            "identical lessons in different projects should not trigger duplicate_active_lesson: {:?}",
            full.regressions
        );
        full.by_project = score_records_by_project(&all_records, &projects);
        assert_eq!(full.by_project.len(), 2);
        assert_eq!(full.by_project[0].project_name, "Alpha");
        assert!((full.by_project[0].decision_resolution_rate - 1.0).abs() < 1e-6);
        assert_eq!(full.by_project[1].project_name, "Beta");
        let rendered = format_human_report(&full);
        assert!(rendered.contains("Per-Project Breakdown"));
        assert!(rendered.contains("Alpha [proj-a]"));
        assert!(rendered.contains("Beta [proj-b]"));
    }
}
