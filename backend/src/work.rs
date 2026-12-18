use crate::db::Database;
use crate::models::WorkOverlapSuggestion;
use crate::routes::AppState;
use crate::ws::ServerEvent;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use uuid::Uuid;

const MAX_TITLE_CHARS: usize = 140;
const MAX_SUMMARY_CHARS: usize = 500;
const MAX_NOTE_CHARS: usize = 2000;
const MAX_RECENT_NOTES: usize = 25;

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn cap_text(raw: &str, max_chars: usize) -> String {
    raw.trim().chars().take(max_chars).collect::<String>().trim().to_string()
}

pub fn normalize_work_status(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "in_flight" | "in-flight" | "inflight" | "active" | "started" | "in_progress" => {
            Ok("in_flight".to_string())
        }
        "blocked" | "paused" => Ok("blocked".to_string()),
        "review" | "in_review" | "in-review" => Ok("review".to_string()),
        "done" | "completed" | "closed" | "archived" => Ok("done".to_string()),
        other => Err(format!(
            "Invalid work status '{other}': must be one of 'in_flight', 'blocked', 'review', or 'done'"
        )),
    }
}

/// Extract Linear-style issue keys (`ENG-123`, `PRD-42`) from free text, branches, or titles.
pub fn extract_linear_keys(text: &str) -> Vec<String> {
    const IGNORED_PREFIXES: &[&str] = &[
        "UTF", "SHA", "MD", "HTTP", "HTTPS", "TLS", "SSL", "AES", "RSA", "ECDSA", "ISO", "RFC",
        "CVE", "CWE", "BASE", "INT", "UINT", "FLOAT", "ARM", "X86", "AMD", "WIN", "MAC", "IOS",
        "API", "SQL", "TCP", "UDP", "DNS", "SSH", "JWT", "OAuth", "AC",
    ];
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut keys = Vec::new();
    let mut seen = HashSet::new();
    let mut i = 0;

    while i < len {
        if bytes[i].is_ascii_alphabetic() {
            // Require word boundary before prefix (not preceded by ASCII alphanumeric)
            let boundary_before = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if boundary_before {
                let start = i;
                while i < len && bytes[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                let prefix_end = i;
                let prefix_len = prefix_end - start;
                if (2..=8).contains(&prefix_len)
                    && bytes[start].is_ascii_alphabetic()
                    && i < len
                    && bytes[i] == b'-'
                {
                    let dash_idx = i;
                    let num_start = dash_idx + 1;
                    let mut num_end = num_start;
                    while num_end < len && bytes[num_end].is_ascii_digit() {
                        num_end += 1;
                    }
                    let num_len = num_end - num_start;
                    let boundary_after =
                        num_end == len || !bytes[num_end].is_ascii_alphanumeric();
                    if (1..=6).contains(&num_len) && boundary_after {
                        let prefix_raw = &text[start..prefix_end];
                        let digits = &text[num_start..num_end];
                        // Require either uppercase prefix in text OR branch-like lowercase prefix
                        // followed by >= 2 digits (or uppercase prefix with >= 1 digit).
                        let is_upper = prefix_raw
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
                        let is_lower_branch = prefix_raw
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                            && prefix_len >= 2
                            && prefix_len <= 5
                            && num_len >= 2;
                        let prefix_upper = prefix_raw.to_ascii_uppercase();
                        let ignored = IGNORED_PREFIXES
                            .iter()
                            .any(|p| p.eq_ignore_ascii_case(&prefix_upper));
                        let nonzero_digits = digits.bytes().any(|b| b != b'0');
                        if (is_upper || is_lower_branch) && !ignored && nonzero_digits {
                            let key = format!("{prefix_upper}-{digits}");
                            if seen.insert(key.clone()) {
                                keys.push(key);
                            }
                        }
                        i = num_end;
                        continue;
                    }
                }
                continue;
            }
        }
        i += 1;
    }

    keys
}

pub fn normalize_linear_keys(keys: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in keys {
        let extracted = extract_linear_keys(raw);
        if !extracted.is_empty() {
            for k in extracted {
                if seen.insert(k.clone()) {
                    out.push(k);
                }
            }
        } else {
            let trimmed = raw.trim().to_ascii_uppercase();
            if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
                out.push(trimmed);
            }
        }
    }
    out
}

pub fn normalize_areas(areas: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in areas {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let capped: String = trimmed.chars().take(120).collect();
        let key = capped.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(capped);
        }
    }
    out.truncate(20);
    out
}

fn is_default_branch(branch: &str) -> bool {
    matches!(
        branch.trim().to_ascii_lowercase().as_str(),
        "" | "main" | "master" | "head" | "develop" | "dev"
    )
}

fn tokenize_topic(text: &str) -> HashSet<String> {
    const STOPWORDS: &[&str] = &[
        "the", "and", "for", "with", "that", "this", "from", "into", "about", "what", "when",
        "where", "which", "would", "could", "should", "have", "been", "being", "will", "just",
        "like", "some", "more", "very", "also", "then", "than", "make", "work", "chat", "new",
        "fix", "add", "update", "change", "changes", "issue", "ticket", "task", "feature", "bug",
        "help", "need", "want", "please", "code", "file", "files", "test", "tests",
    ];
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 3 && !STOPWORDS.contains(&w.as_str()))
        .collect()
}

// ============================================================================
// Models
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkItem {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub status: String, // "in_flight" | "blocked" | "review" | "done"
    pub project_id: Option<String>,
    pub branch: Option<String>,
    pub chat_id: Option<String>,
    pub swarm_id: Option<String>,
    #[serde(default)]
    pub linear_keys: Vec<String>,
    #[serde(default)]
    pub areas: Vec<String>,
    pub owner: String,
    #[serde(default)]
    pub notes_count: usize,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkNote {
    pub id: String,
    pub work_item_id: String,
    pub author: String,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkActivityEntry {
    pub id: String,
    pub work_item_id: String,
    pub work_title: String,
    pub chat_id: Option<String>,
    pub swarm_id: Option<String>,
    pub author: String,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkBoardSnapshot {
    pub items: Vec<WorkItem>,
    pub recent_notes: Vec<WorkActivityEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkItemDetail {
    pub item: WorkItem,
    pub notes: Vec<WorkNote>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpsertWorkItemReq {
    pub id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    #[serde(default)]
    pub swarm_id: Option<String>,
    #[serde(default)]
    pub linear_keys: Option<Vec<String>>,
    #[serde(default)]
    pub areas: Option<Vec<String>>,
    #[serde(default)]
    pub owner: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateWorkItemReq {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub status: Option<String>,
    pub project_id: Option<String>,
    pub branch: Option<String>,
    pub linear_keys: Option<Vec<String>>,
    pub areas: Option<Vec<String>>,
    pub owner: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateWorkNoteReq {
    pub author: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct WorkListQuery {
    pub project_id: Option<String>,
    pub status: Option<String>,
    pub include_done: Option<bool>,
    pub linear_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct WorkOverlapCheckReq {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub text: Option<String>,
    pub project_id: Option<String>,
    pub branch: Option<String>,
    #[serde(default)]
    pub linear_keys: Vec<String>,
    #[serde(default)]
    pub areas: Vec<String>,
    pub exclude_chat_id: Option<String>,
    pub exclude_work_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkOverlapMatch {
    pub work_item_id: String,
    pub title: String,
    pub status: String,
    pub chat_id: Option<String>,
    pub swarm_id: Option<String>,
    pub linear_keys: Vec<String>,
    pub reason: String,
    pub kind: String, // "linear_key" | "branch" | "area" | "topic"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOverlapCheckResp {
    pub overlaps: Vec<WorkOverlapMatch>,
}

// ============================================================================
// Schema & Persistence
// ============================================================================

pub fn init_work_tables(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS work_items (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            summary TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'in_flight',
            project_id TEXT,
            branch TEXT,
            chat_id TEXT,
            swarm_id TEXT,
            linear_keys_json TEXT NOT NULL DEFAULT '[]',
            areas_json TEXT NOT NULL DEFAULT '[]',
            owner TEXT NOT NULL DEFAULT 'user',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS work_notes (
            id TEXT PRIMARY KEY,
            work_item_id TEXT NOT NULL,
            author TEXT NOT NULL DEFAULT 'user',
            text TEXT NOT NULL,
            created_at TEXT NOT NULL,
            FOREIGN KEY (work_item_id) REFERENCES work_items(id) ON DELETE CASCADE
        );

        CREATE UNIQUE INDEX IF NOT EXISTS idx_work_items_chat_id
            ON work_items(chat_id) WHERE chat_id IS NOT NULL;
        CREATE UNIQUE INDEX IF NOT EXISTS idx_work_items_swarm_id
            ON work_items(swarm_id) WHERE swarm_id IS NOT NULL;
        CREATE INDEX IF NOT EXISTS idx_work_items_status_updated
            ON work_items(status, updated_at DESC);
        CREATE INDEX IF NOT EXISTS idx_work_notes_item_created
            ON work_notes(work_item_id, created_at DESC);
        ",
    )
    .map_err(|e| format!("init work tables: {e}"))
}

fn row_to_work_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorkItem> {
    let linear_keys_json: String = r.get(8)?;
    let areas_json: String = r.get(9)?;
    let notes_count_i64: i64 = r.get(11).unwrap_or(0);
    Ok(WorkItem {
        id: r.get(0)?,
        title: r.get(1)?,
        summary: r.get(2)?,
        status: r.get(3)?,
        project_id: r.get(4)?,
        branch: r.get(5)?,
        chat_id: r.get(6)?,
        swarm_id: r.get(7)?,
        linear_keys: serde_json::from_str(&linear_keys_json).unwrap_or_default(),
        areas: serde_json::from_str(&areas_json).unwrap_or_default(),
        owner: r.get(10)?,
        notes_count: notes_count_i64.max(0) as usize,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

const WORK_ITEM_SELECT: &str = "\
SELECT w.id, w.title, w.summary, w.status, w.project_id, w.branch, w.chat_id, w.swarm_id,
       w.linear_keys_json, w.areas_json, w.owner,
       (SELECT COUNT(*) FROM work_notes n WHERE n.work_item_id = w.id) AS notes_count,
       w.created_at, w.updated_at
FROM work_items w";

pub fn list_work_items(
    db: &Database,
    project_id: Option<&str>,
    status: Option<&str>,
    include_done: bool,
    linear_key: Option<&str>,
) -> Result<Vec<WorkItem>, String> {
    let status_filter = match status.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(normalize_work_status(raw)?),
        None => None,
    };
    let linear_filter = linear_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_uppercase());

    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "{WORK_ITEM_SELECT} ORDER BY CASE w.status WHEN 'in_flight' THEN 0 WHEN 'blocked' THEN 1 WHEN 'review' THEN 2 ELSE 3 END, w.updated_at DESC"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], row_to_work_item)
            .map_err(|e| e.to_string())?;
        let mut items = Vec::new();
        for row in rows {
            let item = row.map_err(|e| e.to_string())?;
            if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
                if item.project_id.as_deref() != Some(pid) {
                    continue;
                }
            }
            if let Some(ref st) = status_filter {
                if &item.status != st {
                    continue;
                }
            } else if !include_done && item.status == "done" {
                continue;
            }
            if let Some(ref lk) = linear_filter {
                if !item.linear_keys.iter().any(|k| k.eq_ignore_ascii_case(lk)) {
                    continue;
                }
            }
            items.push(item);
        }
        Ok(items)
    })
}

pub fn list_recent_work_notes(
    db: &Database,
    project_id: Option<&str>,
    limit: usize,
) -> Result<Vec<WorkActivityEntry>, String> {
    let limit = limit.clamp(1, 100) as i64;
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT n.id, n.work_item_id, w.title, w.chat_id, w.swarm_id, n.author, n.text, n.created_at, w.project_id
                 FROM work_notes n
                 JOIN work_items w ON w.id = n.work_item_id
                 ORDER BY n.created_at DESC
                 LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit * 2], |r| {
                Ok((
                    WorkActivityEntry {
                        id: r.get(0)?,
                        work_item_id: r.get(1)?,
                        work_title: r.get(2)?,
                        chat_id: r.get(3)?,
                        swarm_id: r.get(4)?,
                        author: r.get(5)?,
                        text: r.get(6)?,
                        created_at: r.get(7)?,
                    },
                    r.get::<_, Option<String>>(8)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            let (entry, item_pid) = row.map_err(|e| e.to_string())?;
            if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
                if item_pid.as_deref() != Some(pid) {
                    continue;
                }
            }
            out.push(entry);
            if out.len() >= limit as usize {
                break;
            }
        }
        Ok(out)
    })
}

pub fn get_work_item(db: &Database, id: &str) -> Result<Option<WorkItem>, String> {
    db.with_conn(|conn| {
        conn.query_row(
            &format!("{WORK_ITEM_SELECT} WHERE w.id = ?1"),
            params![id],
            row_to_work_item,
        )
        .optional()
        .map_err(|e| e.to_string())
    })
}

pub fn get_work_item_by_chat(db: &Database, chat_id: &str) -> Result<Option<WorkItem>, String> {
    db.with_conn(|conn| {
        conn.query_row(
            &format!("{WORK_ITEM_SELECT} WHERE w.chat_id = ?1"),
            params![chat_id],
            row_to_work_item,
        )
        .optional()
        .map_err(|e| e.to_string())
    })
}

pub fn get_work_item_by_swarm(db: &Database, swarm_id: &str) -> Result<Option<WorkItem>, String> {
    db.with_conn(|conn| {
        conn.query_row(
            &format!("{WORK_ITEM_SELECT} WHERE w.swarm_id = ?1"),
            params![swarm_id],
            row_to_work_item,
        )
        .optional()
        .map_err(|e| e.to_string())
    })
}

pub fn list_notes_for_item(db: &Database, work_item_id: &str) -> Result<Vec<WorkNote>, String> {
    db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT id, work_item_id, author, text, created_at
                 FROM work_notes
                 WHERE work_item_id = ?1
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![work_item_id], |r| {
                Ok(WorkNote {
                    id: r.get(0)?,
                    work_item_id: r.get(1)?,
                    author: r.get(2)?,
                    text: r.get(3)?,
                    created_at: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut notes = Vec::new();
        for row in rows {
            notes.push(row.map_err(|e| e.to_string())?);
        }
        Ok(notes)
    })
}

pub fn upsert_work_item(db: &Database, req: UpsertWorkItemReq) -> Result<WorkItem, String> {
    let title = cap_text(&req.title, MAX_TITLE_CHARS);
    if title.is_empty() {
        return Err("Work item title cannot be empty".to_string());
    }
    let status = match req.status.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => normalize_work_status(raw)?,
        None => "in_flight".to_string(),
    };

    // Resolve existing item by explicit id, chat_id, or swarm_id
    let existing = if let Some(ref id) = req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        get_work_item(db, id)?
    } else if let Some(ref cid) = req.chat_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        get_work_item_by_chat(db, cid)?
    } else if let Some(ref sid) = req.swarm_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        get_work_item_by_swarm(db, sid)?
    } else {
        None
    };

    let now = now_rfc3339();
    if let Some(mut item) = existing {
        item.title = title;
        if let Some(summary) = req.summary {
            item.summary = cap_text(&summary, MAX_SUMMARY_CHARS);
        }
        if req.status.is_some() {
            item.status = status;
        }
        if let Some(pid) = req.project_id {
            let trimmed = pid.trim();
            item.project_id = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
        }
        if let Some(branch) = req.branch {
            let trimmed = branch.trim();
            item.branch = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
        }
        if let Some(cid) = req.chat_id {
            let trimmed = cid.trim();
            if !trimmed.is_empty() {
                item.chat_id = Some(trimmed.to_string());
            }
        }
        if let Some(sid) = req.swarm_id {
            let trimmed = sid.trim();
            if !trimmed.is_empty() {
                item.swarm_id = Some(trimmed.to_string());
            }
        }
        if let Some(keys) = req.linear_keys {
            item.linear_keys = normalize_linear_keys(&keys);
        } else {
            // Merge any newly discovered keys from title/summary/branch
            let mut merged = item.linear_keys.clone();
            merged.extend(extract_linear_keys(&item.title));
            merged.extend(extract_linear_keys(&item.summary));
            if let Some(ref b) = item.branch {
                merged.extend(extract_linear_keys(b));
            }
            item.linear_keys = normalize_linear_keys(&merged);
        }
        if let Some(areas) = req.areas {
            item.areas = normalize_areas(&areas);
        }
        if let Some(owner) = req.owner.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            item.owner = cap_text(owner, 60);
        }
        item.updated_at = now;

        let linear_keys_json =
            serde_json::to_string(&item.linear_keys).unwrap_or_else(|_| "[]".to_string());
        let areas_json = serde_json::to_string(&item.areas).unwrap_or_else(|_| "[]".to_string());
        db.with_conn(|conn| {
            conn.execute(
                "UPDATE work_items
                 SET title = ?1, summary = ?2, status = ?3, project_id = ?4, branch = ?5,
                     chat_id = ?6, swarm_id = ?7, linear_keys_json = ?8, areas_json = ?9,
                     owner = ?10, updated_at = ?11
                 WHERE id = ?12",
                params![
                    item.title,
                    item.summary,
                    item.status,
                    item.project_id,
                    item.branch,
                    item.chat_id,
                    item.swarm_id,
                    linear_keys_json,
                    areas_json,
                    item.owner,
                    item.updated_at,
                    item.id,
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })?;
        return get_work_item(db, &item.id)?
            .ok_or_else(|| "Updated work item missing".to_string());
    }

    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("wrk_{}", &Uuid::new_v4().simple().to_string()[..10]));
    let summary = req
        .summary
        .as_deref()
        .map(|s| cap_text(s, MAX_SUMMARY_CHARS))
        .unwrap_or_default();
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
    let chat_id = req
        .chat_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let swarm_id = req
        .swarm_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut raw_keys = req.linear_keys.unwrap_or_default();
    raw_keys.extend(extract_linear_keys(&title));
    raw_keys.extend(extract_linear_keys(&summary));
    if let Some(ref b) = branch {
        raw_keys.extend(extract_linear_keys(b));
    }
    let linear_keys = normalize_linear_keys(&raw_keys);
    let areas = normalize_areas(&req.areas.unwrap_or_default());
    let owner = req
        .owner
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| cap_text(s, 60))
        .unwrap_or_else(|| "user".to_string());

    let linear_keys_json =
        serde_json::to_string(&linear_keys).unwrap_or_else(|_| "[]".to_string());
    let areas_json = serde_json::to_string(&areas).unwrap_or_else(|_| "[]".to_string());

    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO work_items
             (id, title, summary, status, project_id, branch, chat_id, swarm_id,
              linear_keys_json, areas_json, owner, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id,
                title,
                summary,
                status,
                project_id,
                branch,
                chat_id,
                swarm_id,
                linear_keys_json,
                areas_json,
                owner,
                now,
                now,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })?;

    get_work_item(db, &id)?.ok_or_else(|| "Created work item missing".to_string())
}

pub fn update_work_item(
    db: &Database,
    id: &str,
    req: UpdateWorkItemReq,
) -> Result<Option<WorkItem>, String> {
    let Some(mut item) = get_work_item(db, id)? else {
        return Ok(None);
    };
    if let Some(title) = req.title {
        let capped = cap_text(&title, MAX_TITLE_CHARS);
        if capped.is_empty() {
            return Err("Work item title cannot be empty".to_string());
        }
        item.title = capped;
    }
    if let Some(summary) = req.summary {
        item.summary = cap_text(&summary, MAX_SUMMARY_CHARS);
    }
    if let Some(status) = req.status {
        item.status = normalize_work_status(&status)?;
    }
    if let Some(pid) = req.project_id {
        let trimmed = pid.trim();
        item.project_id = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(branch) = req.branch {
        let trimmed = branch.trim();
        item.branch = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(keys) = req.linear_keys {
        item.linear_keys = normalize_linear_keys(&keys);
    }
    if let Some(areas) = req.areas {
        item.areas = normalize_areas(&areas);
    }
    if let Some(owner) = req.owner.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        item.owner = cap_text(owner, 60);
    }
    item.updated_at = now_rfc3339();

    let linear_keys_json =
        serde_json::to_string(&item.linear_keys).unwrap_or_else(|_| "[]".to_string());
    let areas_json = serde_json::to_string(&item.areas).unwrap_or_else(|_| "[]".to_string());
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE work_items
             SET title = ?1, summary = ?2, status = ?3, project_id = ?4, branch = ?5,
                 linear_keys_json = ?6, areas_json = ?7, owner = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                item.title,
                item.summary,
                item.status,
                item.project_id,
                item.branch,
                linear_keys_json,
                areas_json,
                item.owner,
                item.updated_at,
                item.id,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })?;
    get_work_item(db, &item.id)
}

pub fn delete_work_item(db: &Database, id: &str) -> Result<bool, String> {
    db.with_conn(|conn| {
        let affected = conn
            .execute("DELETE FROM work_items WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(affected > 0)
    })
}

pub fn mark_work_item_done_for_chat(db: &Database, chat_id: &str) -> Result<Option<WorkItem>, String> {
    let Some(item) = get_work_item_by_chat(db, chat_id)? else {
        return Ok(None);
    };
    if item.status == "done" {
        return Ok(None);
    }
    update_work_item(
        db,
        &item.id,
        UpdateWorkItemReq {
            status: Some("done".to_string()),
            ..Default::default()
        },
    )
}

pub fn mark_work_item_done_for_swarm(
    db: &Database,
    swarm_id: &str,
) -> Result<Option<WorkItem>, String> {
    let Some(item) = get_work_item_by_swarm(db, swarm_id)? else {
        return Ok(None);
    };
    if item.status == "done" {
        return Ok(None);
    }
    update_work_item(
        db,
        &item.id,
        UpdateWorkItemReq {
            status: Some("done".to_string()),
            ..Default::default()
        },
    )
}

pub fn add_work_note(
    db: &Database,
    work_item_id: &str,
    author: Option<&str>,
    text: &str,
) -> Result<Option<WorkNote>, String> {
    if get_work_item(db, work_item_id)?.is_none() {
        return Ok(None);
    }
    let clean_text = cap_text(text, MAX_NOTE_CHARS);
    if clean_text.is_empty() {
        return Err("Work note text cannot be empty".to_string());
    }
    let clean_author = author
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| cap_text(s, 60))
        .unwrap_or_else(|| "user".to_string());
    let now = now_rfc3339();
    let note = WorkNote {
        id: format!("wn_{}", &Uuid::new_v4().simple().to_string()[..10]),
        work_item_id: work_item_id.to_string(),
        author: clean_author,
        text: clean_text,
        created_at: now.clone(),
    };
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO work_notes (id, work_item_id, author, text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                note.id,
                note.work_item_id,
                note.author,
                note.text,
                note.created_at
            ],
        )
        .map_err(|e| e.to_string())?;
        let _ = conn.execute(
            "UPDATE work_items SET updated_at = ?1 WHERE id = ?2",
            params![now, work_item_id],
        );
        Ok(())
    })?;
    Ok(Some(note))
}

// ============================================================================
// Deterministic Overlap Detection
// ============================================================================

pub fn find_deterministic_overlaps(
    db: &Database,
    req: &WorkOverlapCheckReq,
) -> Result<Vec<WorkOverlapMatch>, String> {
    let active_items = list_work_items(db, None, None, false, None)?;
    if active_items.is_empty() {
        return Ok(Vec::new());
    }

    let mut query_keys = req.linear_keys.clone();
    if let Some(ref t) = req.title {
        query_keys.extend(extract_linear_keys(t));
    }
    if let Some(ref s) = req.summary {
        query_keys.extend(extract_linear_keys(s));
    }
    if let Some(ref x) = req.text {
        query_keys.extend(extract_linear_keys(x));
    }
    if let Some(ref b) = req.branch {
        query_keys.extend(extract_linear_keys(b));
    }
    let query_keys: HashSet<String> = normalize_linear_keys(&query_keys)
        .into_iter()
        .map(|k| k.to_ascii_uppercase())
        .collect();

    let query_areas: HashSet<String> = normalize_areas(&req.areas)
        .into_iter()
        .map(|a| a.to_ascii_lowercase())
        .collect();

    let query_branch = req
        .branch
        .as_deref()
        .map(str::trim)
        .filter(|b| !is_default_branch(b));

    let combined_text = [
        req.title.as_deref().unwrap_or(""),
        req.summary.as_deref().unwrap_or(""),
        req.text.as_deref().unwrap_or(""),
    ]
    .join(" ");
    let query_tokens = tokenize_topic(&combined_text);

    let mut matches: Vec<(u8, WorkOverlapMatch)> = Vec::new();

    for item in active_items {
        if let Some(ref ex_chat) = req.exclude_chat_id {
            if item.chat_id.as_deref() == Some(ex_chat.as_str()) {
                continue;
            }
        }
        if let Some(ref ex_work) = req.exclude_work_id {
            if &item.id == ex_work {
                continue;
            }
        }

        // 1. Exact Linear key match (highest priority, cross-project)
        let shared_keys: Vec<String> = item
            .linear_keys
            .iter()
            .filter(|k| query_keys.contains(&k.to_ascii_uppercase()))
            .cloned()
            .collect();
        if !shared_keys.is_empty() {
            matches.push((
                0,
                WorkOverlapMatch {
                    work_item_id: item.id,
                    title: item.title,
                    status: item.status,
                    chat_id: item.chat_id,
                    swarm_id: item.swarm_id,
                    linear_keys: item.linear_keys,
                    reason: format!("Already in flight for {}", shared_keys.join(", ")),
                    kind: "linear_key".to_string(),
                },
            ));
            continue;
        }

        let same_project = match (&req.project_id, &item.project_id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };

        // 2. Same non-default branch in the same project
        if same_project {
            if let (Some(qb), Some(ib)) = (
                query_branch,
                item.branch.as_deref().map(str::trim).filter(|b| !is_default_branch(b)),
            ) {
                if qb.eq_ignore_ascii_case(ib) {
                    matches.push((
                        1,
                        WorkOverlapMatch {
                            work_item_id: item.id,
                            title: item.title,
                            status: item.status,
                            chat_id: item.chat_id,
                            swarm_id: item.swarm_id,
                            linear_keys: item.linear_keys,
                            reason: format!("Same branch `{ib}` is already in flight"),
                            kind: "branch".to_string(),
                        },
                    ));
                    continue;
                }
            }
        }

        // 3. Shared touched areas in the same project
        if same_project && !query_areas.is_empty() && !item.areas.is_empty() {
            let shared_areas: Vec<String> = item
                .areas
                .iter()
                .filter(|a| query_areas.contains(&a.to_ascii_lowercase()))
                .cloned()
                .collect();
            if !shared_areas.is_empty() {
                matches.push((
                    2,
                    WorkOverlapMatch {
                        work_item_id: item.id,
                        title: item.title,
                        status: item.status,
                        chat_id: item.chat_id,
                        swarm_id: item.swarm_id,
                        linear_keys: item.linear_keys,
                        reason: format!(
                            "Touches the same area ({})",
                            shared_areas.into_iter().take(2).collect::<Vec<_>>().join(", ")
                        ),
                        kind: "area".to_string(),
                    },
                ));
                continue;
            }
        }

        // 4. Token overlap on title + summary (same project or projectless)
        if same_project && query_tokens.len() >= 2 {
            let item_tokens = tokenize_topic(&format!("{} {}", item.title, item.summary));
            if item_tokens.len() >= 2 {
                let shared: Vec<&String> = query_tokens.intersection(&item_tokens).collect();
                let min_len = query_tokens.len().min(item_tokens.len());
                let ratio = shared.len() as f32 / min_len as f32;
                if shared.len() >= 2 && ratio >= 0.55 {
                    matches.push((
                        3,
                        WorkOverlapMatch {
                            work_item_id: item.id,
                            title: item.title,
                            status: item.status,
                            chat_id: item.chat_id,
                            swarm_id: item.swarm_id,
                            linear_keys: item.linear_keys,
                            reason: format!(
                                "Looks related to in-flight work ({} matching keywords)",
                                shared.len()
                            ),
                            kind: "topic".to_string(),
                        },
                    ));
                }
            }
        }
    }

    matches.sort_by_key(|(priority, _)| *priority);
    Ok(matches.into_iter().take(5).map(|(_, m)| m).collect())
}

pub fn overlap_match_to_suggestion(m: &WorkOverlapMatch) -> WorkOverlapSuggestion {
    WorkOverlapSuggestion {
        work_item_id: m.work_item_id.clone(),
        work_title: m.title.clone(),
        existing_chat_id: m.chat_id.clone(),
        existing_swarm_id: m.swarm_id.clone(),
        linear_keys: m.linear_keys.clone(),
        reason: m.reason.clone(),
        kind: m.kind.clone(),
        detected_at: now_rfc3339(),
    }
}

// ============================================================================
// HTTP Routes
// ============================================================================

fn err_resp(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

pub fn work_router() -> Router<AppState> {
    Router::new()
        .route("/api/work", get(api_list_work).post(api_upsert_work))
        .route("/api/work/check", post(api_check_overlap))
        .route(
            "/api/work/{id}",
            get(api_get_work)
                .patch(api_update_work)
                .delete(api_delete_work),
        )
        .route(
            "/api/work/{id}/notes",
            get(api_list_work_notes).post(api_add_work_note),
        )
}

async fn api_list_work(
    State(state): State<AppState>,
    Query(q): Query<WorkListQuery>,
) -> Response {
    let include_done = q.include_done.unwrap_or(true);
    let items = match list_work_items(
        &state.db,
        q.project_id.as_deref(),
        q.status.as_deref(),
        include_done,
        q.linear_key.as_deref(),
    ) {
        Ok(items) => items,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    let recent_notes =
        match list_recent_work_notes(&state.db, q.project_id.as_deref(), MAX_RECENT_NOTES) {
            Ok(notes) => notes,
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
    Json(WorkBoardSnapshot {
        items,
        recent_notes,
    })
    .into_response()
}

async fn api_upsert_work(
    State(state): State<AppState>,
    Json(req): Json<UpsertWorkItemReq>,
) -> Response {
    match upsert_work_item(&state.db, req) {
        Ok(item) => {
            state.events.publish(ServerEvent::WorkUpdated {
                work_item_id: Some(item.id.clone()),
            });
            (StatusCode::CREATED, Json(item)).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn api_get_work(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match get_work_item(&state.db, &id) {
        Ok(Some(item)) => match list_notes_for_item(&state.db, &id) {
            Ok(notes) => Json(WorkItemDetail { item, notes }).into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Work item not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_update_work(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateWorkItemReq>,
) -> Response {
    match update_work_item(&state.db, &id, req) {
        Ok(Some(item)) => {
            state.events.publish(ServerEvent::WorkUpdated {
                work_item_id: Some(item.id.clone()),
            });
            Json(item).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Work item not found"),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn api_delete_work(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match delete_work_item(&state.db, &id) {
        Ok(true) => {
            state.events.publish(ServerEvent::WorkUpdated {
                work_item_id: Some(id),
            });
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Work item not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_list_work_notes(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match get_work_item(&state.db, &id) {
        Ok(Some(_)) => match list_notes_for_item(&state.db, &id) {
            Ok(notes) => Json(notes).into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Work item not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_add_work_note(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreateWorkNoteReq>,
) -> Response {
    match add_work_note(&state.db, &id, req.author.as_deref(), &req.text) {
        Ok(Some(note)) => {
            state.events.publish(ServerEvent::WorkUpdated {
                work_item_id: Some(id),
            });
            (StatusCode::CREATED, Json(note)).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Work item not found"),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn api_check_overlap(
    State(state): State<AppState>,
    Json(req): Json<WorkOverlapCheckReq>,
) -> Response {
    match find_deterministic_overlaps(&state.db, &req) {
        Ok(overlaps) => Json(WorkOverlapCheckResp { overlaps }).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_linear_keys_and_ignores_noise() {
        let keys = extract_linear_keys(
            "Fix ENG-123 and prd-456 with UTF-8 and SHA-256 on branch feat/eng-789-login",
        );
        assert_eq!(keys, vec!["ENG-123", "PRD-456", "ENG-789"]);
    }

    #[test]
    fn crud_notes_and_deterministic_overlap() {
        let db = Database::open_in_memory().unwrap();
        let item = upsert_work_item(
            &db,
            UpsertWorkItemReq {
                title: "Refactor OAuth token refresh for ENG-42".into(),
                summary: Some("Updating refresh token rotation in backend auth".into()),
                project_id: Some("p1".into()),
                branch: Some("feat/eng-42-oauth".into()),
                chat_id: Some("chat_1".into()),
                areas: Some(vec!["backend/src/auth.rs".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(item.linear_keys, vec!["ENG-42"]);
        assert_eq!(item.status, "in_flight");

        let note = add_work_note(&db, &item.id, Some("claude"), "Touching auth.rs")
            .unwrap()
            .unwrap();
        assert_eq!(note.author, "claude");

        // Linear key overlap from another chat
        let overlaps = find_deterministic_overlaps(
            &db,
            &WorkOverlapCheckReq {
                title: Some("Start ENG-42".into()),
                exclude_chat_id: Some("chat_2".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(overlaps.len(), 1);
        assert_eq!(overlaps[0].kind, "linear_key");
        assert_eq!(overlaps[0].chat_id.as_deref(), Some("chat_1"));

        // Self-chat is excluded
        let self_overlaps = find_deterministic_overlaps(
            &db,
            &WorkOverlapCheckReq {
                title: Some("Start ENG-42".into()),
                exclude_chat_id: Some("chat_1".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(self_overlaps.is_empty());

        // Marking done removes it from overlap checks
        mark_work_item_done_for_chat(&db, "chat_1").unwrap();
        let after_done = find_deterministic_overlaps(
            &db,
            &WorkOverlapCheckReq {
                title: Some("Start ENG-42".into()),
                exclude_chat_id: Some("chat_2".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(after_done.is_empty());
    }

    #[test]
    fn chat_overlap_dismissal_and_archive_lifecycle() {
        use crate::models::{CreateChatReq, UpdateChatReq};

        let db = Database::open_in_memory().unwrap();
        let c1 = db
            .create_chat(CreateChatReq {
                title: Some("Work on ENG-99 auth".into()),
                ..Default::default()
            })
            .unwrap();
        let c2 = db
            .create_chat(CreateChatReq {
                title: Some("Another ENG-99 chat".into()),
                ..Default::default()
            })
            .unwrap();

        let w1 = upsert_work_item(
            &db,
            UpsertWorkItemReq {
                title: c1.title.clone(),
                chat_id: Some(c1.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(w1.linear_keys, vec!["ENG-99"]);

        let overlaps = find_deterministic_overlaps(
            &db,
            &WorkOverlapCheckReq {
                title: Some(c2.title.clone()),
                exclude_chat_id: Some(c2.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(overlaps.len(), 1);
        let suggestion = overlap_match_to_suggestion(&overlaps[0]);

        let updated = db
            .set_chat_work_overlap(&c2.id, Some(suggestion.clone()))
            .unwrap()
            .unwrap();
        assert_eq!(
            updated.work_overlap.as_ref().unwrap().work_item_id,
            w1.id
        );

        // Dismissing clears work_overlap and suppresses re-raising the same work_item_id
        let dismissed = db
            .update_chat(
                &c2.id,
                UpdateChatReq {
                    dismiss_work_overlap: true,
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(dismissed.work_overlap.is_none());
        assert!(db
            .set_chat_work_overlap(&c2.id, Some(suggestion))
            .unwrap()
            .is_none());

        // Archiving c1 marks its work item done
        db.update_chat(
            &c1.id,
            UpdateChatReq {
                archived: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let w1_after = get_work_item(&db, &w1.id).unwrap().unwrap();
        assert_eq!(w1_after.status, "done");
    }
}
