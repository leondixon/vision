use crate::db::Database;
use crate::git_diff;
use crate::models::{AppSettings, AttachedContextItem, BrowserScreenshot};
use crate::ws::{EventHub, ServerEvent};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

// Valid 1x1 PNG (transparent/indigo pixel) for offline/mock browser capture fallback
const MINIMAL_PNG_BYTES: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR chunk
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // 1x1
    0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xDE, // 8-bit RGB + CRC
    0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, // IDAT chunk
    0x08, 0xD7, 0x63, 0x68, 0xA0, 0xF8, 0x0F, 0x00, 0x02, 0x08, 0x01, 0x7E, // zlib data
    0x8B, 0x9F, 0x70, 0x7B, // CRC
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, // IEND chunk
    0xAE, 0x42, 0x60, 0x82, // CRC
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinearComment {
    pub id: String,
    pub author: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinearIssue {
    pub id: String,
    pub identifier: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub priority: String,
    pub assignee: String,
    pub labels: Vec<String>,
    pub url: String,
    pub comments: Vec<LinearComment>,
    pub updated_at: String,
}

fn deserialize_optional_string_or_number<'de, D>(
    deserializer: D,
) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<Value>::deserialize(deserializer)?;
    Ok(match opt {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(other) => Some(other.to_string()),
    })
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinearUpdateReq {
    pub title: Option<String>,
    pub status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_or_number")]
    pub priority: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LinearCommentReq {
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackChannel {
    pub id: String,
    pub name: String,
    pub topic: String,
    pub member_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackMessage {
    pub ts: String,
    pub channel: String,
    pub user: String,
    pub text: String,
    pub thread_ts: Option<String>,
    pub reply_count: usize,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SlackPostReq {
    pub channel: String,
    pub text: String,
    pub thread_ts: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrowserCaptureReq {
    pub url: String,
    pub title: Option<String>,
    pub source_path: Option<String>,
    pub chat_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalServiceStatus {
    pub configured: bool,
    pub mock: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowserServiceStatus {
    pub playwright_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalIntegrationsStatus {
    pub mock_integrations: bool,
    pub linear: ExternalServiceStatus,
    pub slack: ExternalServiceStatus,
    pub browser: BrowserServiceStatus,
}

struct MockStore {
    linear_issues: Vec<LinearIssue>,
    slack_channels: Vec<SlackChannel>,
    slack_messages: HashMap<String, Vec<SlackMessage>>,
    msg_seq: u64,
}

impl MockStore {
    fn seeded() -> Self {
        let linear_issues = vec![
            LinearIssue {
                id: "lin-eng-101".into(),
                identifier: "ENG-101".into(),
                title: "Implement ACP multi-agent session persistence".into(),
                description: "Keep ACP stdio sessions warm per (chat_id, agent_id, cwd) and forward interactive tool permission prompts to the Clankers UI over WebSocket.".into(),
                status: "In Progress".into(),
                priority: "High".into(),
                assignee: "Alice Chen".into(),
                labels: vec!["backend".into(), "acp".into(), "milestone-1".into()],
                url: "https://linear.app/clankers/issue/ENG-101".into(),
                comments: vec![
                    LinearComment {
                        id: "c-101-1".into(),
                        author: "Alice Chen".into(),
                        body: "Drafted AcpSessionManager with per-chat session reuse and token minting.".into(),
                        created_at: "2026-04-12T09:15:00Z".into(),
                    },
                    LinearComment {
                        id: "c-101-2".into(),
                        author: "Bob Patel".into(),
                        body: "Make sure raw LINEAR_API_KEY and SLACK_BOT_TOKEN are stripped from agent subprocesses.".into(),
                        created_at: "2026-04-12T10:40:00Z".into(),
                    },
                ],
                updated_at: "2026-04-12T10:40:00Z".into(),
            },
            LinearIssue {
                id: "lin-eng-102".into(),
                identifier: "ENG-102".into(),
                title: "Add human-in-the-loop approval gate for external writes".into(),
                description: "All mutating Linear and Slack endpoints invoked by agent sessions must pause until the user approves, edits, or rejects the action in the UI.".into(),
                status: "In Review".into(),
                priority: "Urgent".into(),
                assignee: "Bob Patel".into(),
                labels: vec!["security".into(), "integrations".into()],
                url: "https://linear.app/clankers/issue/ENG-102".into(),
                comments: vec![LinearComment {
                    id: "c-102-1".into(),
                    author: "Carol Wu".into(),
                    body: "Verified that editing the Slack message body in ApprovalCard sends the modified text.".into(),
                    created_at: "2026-04-13T14:20:00Z".into(),
                }],
                updated_at: "2026-04-13T14:20:00Z".into(),
            },
            LinearIssue {
                id: "lin-eng-103".into(),
                identifier: "ENG-103".into(),
                title: "Support thread handoff with live git diff preview".into(),
                description: "Allow handing off a chat thread from one ACP agent to another with an editable summary and current working tree diff.".into(),
                status: "Todo".into(),
                priority: "Medium".into(),
                assignee: "Carol Wu".into(),
                labels: vec!["workflow".into(), "git".into()],
                url: "https://linear.app/clankers/issue/ENG-103".into(),
                comments: vec![],
                updated_at: "2026-04-14T08:00:00Z".into(),
            },
            LinearIssue {
                id: "lin-eng-104".into(),
                identifier: "ENG-104".into(),
                title: "Add accessibility keyboard navigation to Context Drawer".into(),
                description: "Ensure role=tablist, arrow keys, and aria-selected work across Linear, Slack, and Git Diff tabs.".into(),
                status: "Backlog".into(),
                priority: "Low".into(),
                assignee: "Dave Kim".into(),
                labels: vec!["ui".into(), "a11y".into()],
                url: "https://linear.app/clankers/issue/ENG-104".into(),
                comments: vec![LinearComment {
                    id: "c-104-1".into(),
                    author: "Dave Kim".into(),
                    body: "Follow AGENTS.md accessibility-first defaults for every drawer tab and attach button.".into(),
                    created_at: "2026-04-14T11:30:00Z".into(),
                }],
                updated_at: "2026-04-14T11:30:00Z".into(),
            },
        ];

        let slack_channels = vec![
            SlackChannel {
                id: "C01-ENG".into(),
                name: "engineering".into(),
                topic: "Core Clankers backend, ACP protocol, and desktop app".into(),
                member_count: 14,
            },
            SlackChannel {
                id: "C02-PROD".into(),
                name: "product".into(),
                topic: "Product roadmap, user feedback, and release milestones".into(),
                member_count: 9,
            },
            SlackChannel {
                id: "C03-INC".into(),
                name: "incidents".into(),
                topic: "Production incidents, alerts, and postmortems".into(),
                member_count: 18,
            },
        ];

        let mut slack_messages: HashMap<String, Vec<SlackMessage>> = HashMap::new();
        slack_messages.insert(
            "C01-ENG".into(),
            vec![
                SlackMessage {
                    ts: "1713000100.000100".into(),
                    channel: "C01-ENG".into(),
                    user: "alice".into(),
                    text: "Heads up: ENG-101 ACP session reuse is ready for testing with clankers-mock-acp.".into(),
                    thread_ts: None,
                    reply_count: 2,
                    created_at: "2026-04-13T16:00:00Z".into(),
                },
                SlackMessage {
                    ts: "1713000120.000200".into(),
                    channel: "C01-ENG".into(),
                    user: "bob".into(),
                    text: "Nice! Does it strip LINEAR_API_KEY and SLACK_BOT_TOKEN before spawning?".into(),
                    thread_ts: Some("1713000100.000100".into()),
                    reply_count: 0,
                    created_at: "2026-04-13T16:02:00Z".into(),
                },
                SlackMessage {
                    ts: "1713000150.000300".into(),
                    channel: "C01-ENG".into(),
                    user: "alice".into(),
                    text: "Yes, only scoped CLANKERS_SESSION_TOKEN is injected so agents go through the approval gate.".into(),
                    thread_ts: Some("1713000100.000100".into()),
                    reply_count: 0,
                    created_at: "2026-04-13T16:05:00Z".into(),
                },
                SlackMessage {
                    ts: "1713004000.000400".into(),
                    channel: "C01-ENG".into(),
                    user: "carol".into(),
                    text: "Updated the Context Drawer to attach Linear issues and Slack threads directly into prompts.".into(),
                    thread_ts: None,
                    reply_count: 0,
                    created_at: "2026-04-14T09:10:00Z".into(),
                },
            ],
        );
        slack_messages.insert(
            "C02-PROD".into(),
            vec![
                SlackMessage {
                    ts: "1713010100.000100".into(),
                    channel: "C02-PROD".into(),
                    user: "pm-maya".into(),
                    text: "Milestone 2 demo checklist: attach ENG-101, run agent, approve Slack summary post.".into(),
                    thread_ts: None,
                    reply_count: 1,
                    created_at: "2026-04-14T10:00:00Z".into(),
                },
                SlackMessage {
                    ts: "1713010200.000200".into(),
                    channel: "C02-PROD".into(),
                    user: "dave".into(),
                    text: "Also showing thread handoff from Antigravity to Claude Code with git diff preview!".into(),
                    thread_ts: Some("1713010100.000100".into()),
                    reply_count: 0,
                    created_at: "2026-04-14T10:05:00Z".into(),
                },
            ],
        );
        slack_messages.insert(
            "C03-INC".into(),
            vec![
                SlackMessage {
                    ts: "1713020100.000100".into(),
                    channel: "C03-INC".into(),
                    user: "oncall-bot".into(),
                    text: "[RESOLVED] Elevated WebSocket reconnect rate during local server restart — fixed with exponential backoff.".into(),
                    thread_ts: None,
                    reply_count: 1,
                    created_at: "2026-04-14T12:00:00Z".into(),
                },
                SlackMessage {
                    ts: "1713020200.000200".into(),
                    channel: "C03-INC".into(),
                    user: "alice".into(),
                    text: "Postmortem linked to ENG-103; zero data loss observed.".into(),
                    thread_ts: Some("1713020100.000100".into()),
                    reply_count: 0,
                    created_at: "2026-04-14T12:12:00Z".into(),
                },
            ],
        );

        Self {
            linear_issues,
            slack_channels,
            slack_messages,
            msg_seq: 1713090000,
        }
    }

    fn resolve_channel_id(&self, input: &str) -> String {
        let trimmed = input.trim().trim_start_matches('#');
        if let Some(ch) = self.slack_channels.iter().find(|c| {
            c.id.eq_ignore_ascii_case(trimmed) || c.name.eq_ignore_ascii_case(trimmed)
        }) {
            ch.id.clone()
        } else {
            trimmed.to_string()
        }
    }
}

fn env_flag_true(name: &str) -> bool {
    env::var(name)
        .map(|v| {
            let l = v.trim().to_ascii_lowercase();
            l == "1" || l == "true" || l == "yes"
        })
        .unwrap_or(false)
}

fn env_non_empty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn find_playwright_binary() -> Option<PathBuf> {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let cand = dir.join("playwright");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

#[derive(Clone)]
pub struct ExternalIntegrations {
    mock: Arc<RwLock<MockStore>>,
    http: reqwest::Client,
}

impl Default for ExternalIntegrations {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalIntegrations {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            mock: Arc::new(RwLock::new(MockStore::seeded())),
            http,
        }
    }

    pub fn is_mock_global(settings: &AppSettings) -> bool {
        env_flag_true("MOCK_INTEGRATIONS") || settings.mock_integrations
    }

    pub fn linear_api_key(settings: &AppSettings) -> Option<String> {
        let from_settings = settings.linear_api_key.trim();
        if !from_settings.is_empty() {
            return Some(from_settings.to_string());
        }
        env_non_empty("LINEAR_API_KEY")
    }

    pub fn slack_bot_token(settings: &AppSettings) -> Option<String> {
        let from_settings = settings.slack_bot_token.trim();
        if !from_settings.is_empty() {
            return Some(from_settings.to_string());
        }
        env_non_empty("SLACK_BOT_TOKEN")
    }

    pub fn is_linear_mock(settings: &AppSettings) -> bool {
        Self::is_mock_global(settings)
    }

    pub fn is_slack_mock(settings: &AppSettings) -> bool {
        Self::is_mock_global(settings)
    }

    pub fn status(&self, settings: &AppSettings) -> ExternalIntegrationsStatus {
        let linear_key = Self::linear_api_key(settings).is_some();
        let slack_key = Self::slack_bot_token(settings).is_some();
        let mock_global = Self::is_mock_global(settings);
        ExternalIntegrationsStatus {
            mock_integrations: mock_global,
            linear: ExternalServiceStatus {
                configured: linear_key,
                mock: mock_global,
            },
            slack: ExternalServiceStatus {
                configured: slack_key,
                mock: mock_global,
            },
            browser: BrowserServiceStatus {
                playwright_available: find_playwright_binary().is_some(),
            },
        }
    }

    // ========================================================================
    // Linear
    // ========================================================================

    pub async fn list_linear_issues(
        &self,
        query: Option<&str>,
        status: Option<&str>,
        settings: &AppSettings,
    ) -> Result<(bool, Vec<LinearIssue>), String> {
        if Self::is_linear_mock(settings) {
            let store = self.mock.read().map_err(|e| e.to_string())?;
            let q = query.unwrap_or("").trim().to_ascii_lowercase();
            let st = status.unwrap_or("").trim().to_ascii_lowercase();
            let filtered = store
                .linear_issues
                .iter()
                .filter(|issue| {
                    let matches_q = q.is_empty()
                        || issue.identifier.to_ascii_lowercase().contains(&q)
                        || issue.title.to_ascii_lowercase().contains(&q)
                        || issue.description.to_ascii_lowercase().contains(&q)
                        || issue.assignee.to_ascii_lowercase().contains(&q)
                        || issue
                            .labels
                            .iter()
                            .any(|l| l.to_ascii_lowercase().contains(&q));
                    let matches_st =
                        st.is_empty() || issue.status.to_ascii_lowercase().contains(&st);
                    matches_q && matches_st
                })
                .cloned()
                .collect();
            return Ok((true, filtered));
        }

        let api_key = Self::linear_api_key(settings)
            .ok_or("Linear API key is not configured. Add a Linear API key in Settings → Integrations or set LINEAR_API_KEY.")?;
        let gql = r#"
            query ListIssues {
                issues(first: 50, orderBy: updatedAt) {
                    nodes {
                        id
                        identifier
                        title
                        description
                        priorityLabel
                        url
                        updatedAt
                        state { name }
                        assignee { name }
                        labels { nodes { name } }
                        comments(first: 10) {
                            nodes {
                                id
                                body
                                createdAt
                                user { name }
                            }
                        }
                    }
                }
            }
        "#;
        let resp = self
            .http
            .post("https://api.linear.app/graphql")
            .header("Authorization", api_key)
            .json(&json!({ "query": gql }))
            .send()
            .await
            .map_err(|e| format!("Linear request failed: {e}"))?;
        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Linear response: {e}"))?;
        if let Some(errs) = body.get("errors") {
            return Err(format!("Linear GraphQL error: {errs}"));
        }
        let nodes = body
            .pointer("/data/issues/nodes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let q = query.unwrap_or("").trim().to_ascii_lowercase();
        let st = status.unwrap_or("").trim().to_ascii_lowercase();
        let issues: Vec<LinearIssue> = nodes
            .iter()
            .map(parse_linear_issue_node)
            .filter(|issue| {
                let matches_q = q.is_empty()
                    || issue.identifier.to_ascii_lowercase().contains(&q)
                    || issue.title.to_ascii_lowercase().contains(&q)
                    || issue.description.to_ascii_lowercase().contains(&q);
                let matches_st = st.is_empty() || issue.status.to_ascii_lowercase().contains(&st);
                matches_q && matches_st
            })
            .collect();
        Ok((false, issues))
    }

    pub async fn get_linear_issue(
        &self,
        id_or_identifier: &str,
        settings: &AppSettings,
    ) -> Result<(bool, LinearIssue), String> {
        let target = id_or_identifier.trim();
        if Self::is_linear_mock(settings) {
            let store = self.mock.read().map_err(|e| e.to_string())?;
            let found = store
                .linear_issues
                .iter()
                .find(|i| {
                    i.id.eq_ignore_ascii_case(target) || i.identifier.eq_ignore_ascii_case(target)
                })
                .cloned()
                .ok_or_else(|| format!("Linear issue '{target}' not found"))?;
            return Ok((true, found));
        }

        let api_key = Self::linear_api_key(settings)
            .ok_or("Linear API key is not configured. Add a Linear API key in Settings → Integrations or set LINEAR_API_KEY.")?;
        let gql = r#"
            query GetIssue($id: String!) {
                issue(id: $id) {
                    id
                    identifier
                    title
                    description
                    priorityLabel
                    url
                    updatedAt
                    state { name }
                    assignee { name }
                    labels { nodes { name } }
                    comments(first: 30) {
                        nodes {
                            id
                            body
                            createdAt
                            user { name }
                        }
                    }
                }
            }
        "#;
        let resp = self
            .http
            .post("https://api.linear.app/graphql")
            .header("Authorization", api_key)
            .json(&json!({ "query": gql, "variables": { "id": target } }))
            .send()
            .await
            .map_err(|e| format!("Linear request failed: {e}"))?;
        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Linear response: {e}"))?;
        if let Some(node) = body.pointer("/data/issue").filter(|v| !v.is_null()) {
            return Ok((false, parse_linear_issue_node(node)));
        }
        Err(format!("Linear issue '{target}' not found"))
    }

    pub async fn add_linear_comment(
        &self,
        id_or_identifier: &str,
        body_text: &str,
        settings: &AppSettings,
    ) -> Result<(bool, LinearComment), String> {
        let trimmed = body_text.trim();
        if trimmed.is_empty() {
            return Err("Comment body cannot be empty".to_string());
        }
        let target = id_or_identifier.trim();
        if Self::is_linear_mock(settings) {
            let mut store = self.mock.write().map_err(|e| e.to_string())?;
            let issue = store
                .linear_issues
                .iter_mut()
                .find(|i| {
                    i.id.eq_ignore_ascii_case(target) || i.identifier.eq_ignore_ascii_case(target)
                })
                .ok_or_else(|| format!("Linear issue '{target}' not found"))?;
            let now = Utc::now().to_rfc3339();
            let comment = LinearComment {
                id: format!("c-{}", Uuid::new_v4()),
                author: settings.user_name.clone(),
                body: trimmed.to_string(),
                created_at: now.clone(),
            };
            issue.comments.push(comment.clone());
            issue.updated_at = now;
            return Ok((true, comment));
        }

        let api_key = Self::linear_api_key(settings)
            .ok_or("Linear API key is not configured. Add a Linear API key in Settings → Integrations or set LINEAR_API_KEY.")?;
        let (_, issue) = self.get_linear_issue(target, settings).await?;
        let gql = r#"
            mutation CreateComment($issueId: String!, $body: String!) {
                commentCreate(input: { issueId: $issueId, body: $body }) {
                    success
                    comment {
                        id
                        body
                        createdAt
                        user { name }
                    }
                }
            }
        "#;
        let resp = self
            .http
            .post("https://api.linear.app/graphql")
            .header("Authorization", api_key)
            .json(&json!({
                "query": gql,
                "variables": { "issueId": issue.id, "body": trimmed }
            }))
            .send()
            .await
            .map_err(|e| format!("Linear request failed: {e}"))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Linear response: {e}"))?;
        let node = val
            .pointer("/data/commentCreate/comment")
            .ok_or_else(|| format!("Failed to create Linear comment: {val}"))?;
        Ok((
            false,
            LinearComment {
                id: node
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                author: node
                    .pointer("/user/name")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown")
                    .to_string(),
                body: node
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or(trimmed)
                    .to_string(),
                created_at: node
                    .get("createdAt")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            },
        ))
    }

    pub async fn update_linear_issue(
        &self,
        id_or_identifier: &str,
        req: LinearUpdateReq,
        settings: &AppSettings,
    ) -> Result<(bool, LinearIssue), String> {
        let target = id_or_identifier.trim();
        if Self::is_linear_mock(settings) {
            let mut store = self.mock.write().map_err(|e| e.to_string())?;
            let issue = store
                .linear_issues
                .iter_mut()
                .find(|i| {
                    i.id.eq_ignore_ascii_case(target) || i.identifier.eq_ignore_ascii_case(target)
                })
                .ok_or_else(|| format!("Linear issue '{target}' not found"))?;
            if let Some(title) = req.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                issue.title = title.to_string();
            }
            if let Some(status) = req
                .status
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                issue.status = status.to_string();
            }
            if let Some(priority) = req
                .priority
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                issue.priority = priority.to_string();
            }
            if let Some(desc) = req.description {
                issue.description = desc;
            }
            issue.updated_at = Utc::now().to_rfc3339();
            return Ok((true, issue.clone()));
        }

        let api_key = Self::linear_api_key(settings)
            .ok_or("Linear API key is not configured. Add a Linear API key in Settings → Integrations or set LINEAR_API_KEY.")?;
        let (_, existing) = self.get_linear_issue(target, settings).await?;
        let mut input = serde_json::Map::new();
        if let Some(t) = req.title.filter(|s| !s.trim().is_empty()) {
            input.insert("title".into(), Value::String(t));
        }
        if let Some(d) = req.description {
            input.insert("description".into(), Value::String(d));
        }
        if let Some(p) = req.priority.as_deref() {
            let pnum = match p.trim().to_ascii_lowercase().as_str() {
                "urgent" | "1" => Some(1),
                "high" | "2" => Some(2),
                "medium" | "3" => Some(3),
                "low" | "4" => Some(4),
                _ => None,
            };
            if let Some(n) = pnum {
                input.insert("priority".into(), json!(n));
            }
        }
        let gql = r#"
            mutation UpdateIssue($id: String!, $input: IssueUpdateInput!) {
                issueUpdate(id: $id, input: $input) {
                    success
                    issue {
                        id
                        identifier
                        title
                        description
                        priorityLabel
                        url
                        updatedAt
                        state { name }
                        assignee { name }
                        labels { nodes { name } }
                        comments(first: 20) {
                            nodes { id body createdAt user { name } }
                        }
                    }
                }
            }
        "#;
        let resp = self
            .http
            .post("https://api.linear.app/graphql")
            .header("Authorization", api_key)
            .json(&json!({
                "query": gql,
                "variables": { "id": existing.id, "input": Value::Object(input) }
            }))
            .send()
            .await
            .map_err(|e| format!("Linear update failed: {e}"))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Linear response: {e}"))?;
        let node = val
            .pointer("/data/issueUpdate/issue")
            .ok_or_else(|| format!("Linear update error: {val}"))?;
        Ok((false, parse_linear_issue_node(node)))
    }

    // ========================================================================
    // Slack
    // ========================================================================

    pub async fn list_slack_channels(
        &self,
        settings: &AppSettings,
    ) -> Result<(bool, Vec<SlackChannel>), String> {
        if Self::is_slack_mock(settings) {
            let store = self.mock.read().map_err(|e| e.to_string())?;
            return Ok((true, store.slack_channels.clone()));
        }

        let token = Self::slack_bot_token(settings)
            .ok_or("Slack Bot token is not configured. Add a Slack Bot token in Settings → Integrations or set SLACK_BOT_TOKEN.")?;
        let resp = self
            .http
            .get("https://slack.com/api/conversations.list")
            .bearer_auth(token)
            .query(&[("types", "public_channel,private_channel"), ("limit", "100")])
            .send()
            .await
            .map_err(|e| format!("Slack request failed: {e}"))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Slack response: {e}"))?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(format!(
                "Slack error: {}",
                val.get("error").and_then(Value::as_str).unwrap_or("unknown")
            ));
        }
        let channels = val
            .get("channels")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|c| SlackChannel {
                id: c.get("id").and_then(Value::as_str).unwrap_or("").into(),
                name: c.get("name").and_then(Value::as_str).unwrap_or("").into(),
                topic: c
                    .pointer("/topic/value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                member_count: c.get("num_members").and_then(Value::as_u64).unwrap_or(0) as usize,
            })
            .collect();
        Ok((false, channels))
    }

    pub async fn get_slack_history(
        &self,
        channel: &str,
        thread_ts: Option<&str>,
        limit: usize,
        settings: &AppSettings,
    ) -> Result<(bool, String, Vec<SlackMessage>), String> {
        let cap = limit.clamp(1, 200);
        if Self::is_slack_mock(settings) {
            let store = self.mock.read().map_err(|e| e.to_string())?;
            let channel_id = store.resolve_channel_id(channel);
            let all = store
                .slack_messages
                .get(&channel_id)
                .cloned()
                .ok_or_else(|| format!("Slack channel '{channel}' not found"))?;
            let msgs: Vec<SlackMessage> = if let Some(ts) = thread_ts
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                all.into_iter()
                    .filter(|m| m.ts == ts || m.thread_ts.as_deref() == Some(ts))
                    .take(cap)
                    .collect()
            } else {
                all.into_iter().take(cap).collect()
            };
            return Ok((true, channel_id, msgs));
        }

        let token = Self::slack_bot_token(settings)
            .ok_or("Slack Bot token is not configured. Add a Slack Bot token in Settings → Integrations or set SLACK_BOT_TOKEN.")?;
        let url = if thread_ts.is_some_and(|s| !s.trim().is_empty()) {
            "https://slack.com/api/conversations.replies"
        } else {
            "https://slack.com/api/conversations.history"
        };
        let mut params = vec![
            ("channel", channel.to_string()),
            ("limit", cap.to_string()),
        ];
        if let Some(ts) = thread_ts.filter(|s| !s.trim().is_empty()) {
            params.push(("ts", ts.to_string()));
        }
        let resp = self
            .http
            .get(url)
            .bearer_auth(token)
            .query(&params)
            .send()
            .await
            .map_err(|e| format!("Slack history failed: {e}"))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Slack response: {e}"))?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(format!(
                "Slack error: {}",
                val.get("error").and_then(Value::as_str).unwrap_or("unknown")
            ));
        }
        let msgs = val
            .get("messages")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|m| {
                let ts = m.get("ts").and_then(Value::as_str).unwrap_or("").to_string();
                SlackMessage {
                    ts: ts.clone(),
                    channel: channel.to_string(),
                    user: m
                        .get("user")
                        .and_then(Value::as_str)
                        .unwrap_or("bot")
                        .to_string(),
                    text: m.get("text").and_then(Value::as_str).unwrap_or("").into(),
                    thread_ts: m
                        .get("thread_ts")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    reply_count: m.get("reply_count").and_then(Value::as_u64).unwrap_or(0) as usize,
                    created_at: Utc::now().to_rfc3339(),
                }
            })
            .collect();
        Ok((false, channel.to_string(), msgs))
    }

    pub async fn post_slack_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        settings: &AppSettings,
    ) -> Result<(bool, String, SlackMessage), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Slack message text cannot be empty".to_string());
        }
        if Self::is_slack_mock(settings) {
            let mut store = self.mock.write().map_err(|e| e.to_string())?;
            let channel_id = store.resolve_channel_id(channel);
            store.msg_seq += 1;
            let ts = format!("{}.000100", store.msg_seq);
            let clean_thread = thread_ts
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let msg = SlackMessage {
                ts,
                channel: channel_id.clone(),
                user: settings.user_name.clone(),
                text: trimmed.to_string(),
                thread_ts: clean_thread.clone(),
                reply_count: 0,
                created_at: Utc::now().to_rfc3339(),
            };
            let entry = store.slack_messages.entry(channel_id.clone()).or_default();
            if let Some(ref parent_ts) = clean_thread {
                if let Some(parent) = entry.iter_mut().find(|m| &m.ts == parent_ts) {
                    parent.reply_count += 1;
                }
            }
            entry.push(msg.clone());
            return Ok((true, channel_id, msg));
        }

        let token = Self::slack_bot_token(settings)
            .ok_or("Slack Bot token is not configured. Add a Slack Bot token in Settings → Integrations or set SLACK_BOT_TOKEN.")?;
        let mut body = json!({
            "channel": channel,
            "text": trimmed,
        });
        if let Some(ts) = thread_ts.map(str::trim).filter(|s| !s.is_empty()) {
            body["thread_ts"] = Value::String(ts.to_string());
        }
        let resp = self
            .http
            .post("https://slack.com/api/chat.postMessage")
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Slack post failed: {e}"))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Slack response: {e}"))?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(format!(
                "Slack error: {}",
                val.get("error").and_then(Value::as_str).unwrap_or("unknown")
            ));
        }
        let ts = val
            .get("ts")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let ch = val
            .get("channel")
            .and_then(Value::as_str)
            .unwrap_or(channel)
            .to_string();
        Ok((
            false,
            ch.clone(),
            SlackMessage {
                ts,
                channel: ch,
                user: settings.user_name.clone(),
                text: trimmed.to_string(),
                thread_ts: thread_ts.map(str::to_string),
                reply_count: 0,
                created_at: Utc::now().to_rfc3339(),
            },
        ))
    }

    // ========================================================================
    // Browser Screenshot Capture
    // ========================================================================

    pub async fn capture_browser_screenshot(
        &self,
        db: &Database,
        events: &EventHub,
        req: BrowserCaptureReq,
        settings: &AppSettings,
    ) -> Result<BrowserScreenshot, String> {
        let page_url = req.url.trim().to_string();
        if page_url.is_empty() {
            return Err("url is required".to_string());
        }
        let id = format!("shot-{}", Uuid::new_v4());
        let filename = format!("{id}.png");
        let dest = db.attachments_dir.join(&filename);
        let title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&page_url)
            .to_string();

        let mut captured = false;

        if let Some(src) = req
            .source_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let src_path = Path::new(src);
            if src_path.is_file() {
                tokio::fs::copy(src_path, &dest)
                    .await
                    .map_err(|e| format!("Failed to copy screenshot file: {e}"))?;
                captured = true;
            }
        }

        if !captured && !Self::is_mock_global(settings) {
            if let Some(pw) = find_playwright_binary() {
                let mut cmd = Command::new(pw);
                cmd.args(["screenshot", &page_url])
                    .arg(&dest)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .kill_on_drop(true);
                if let Ok(Ok(status)) =
                    tokio::time::timeout(Duration::from_secs(15), cmd.status()).await
                {
                    if status.success() && dest.is_file() {
                        captured = true;
                    }
                }
            }
        }

        if !captured {
            tokio::fs::write(&dest, MINIMAL_PNG_BYTES)
                .await
                .map_err(|e| format!("Failed to write screenshot PNG: {e}"))?;
        }

        let shot = BrowserScreenshot {
            id,
            chat_id: req
                .chat_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            page_url,
            title,
            filename: filename.clone(),
            path: dest.to_string_lossy().to_string(),
            url: format!("/api/attachments/{filename}"),
            created_at: Utc::now().to_rfc3339(),
        };

        db.save_screenshot(&shot)?;
        events.publish(ServerEvent::BrowserScreenshot(shot.clone()));
        Ok(shot)
    }

    // ========================================================================
    // Context Pre-Fetch Block for Prompts
    // ========================================================================

    pub async fn fetch_context_prompt_block(
        &self,
        items: &[AttachedContextItem],
        workspace_dir: Option<&Path>,
        settings: &AppSettings,
    ) -> String {
        if items.is_empty() {
            return String::new();
        }
        let mut sections: Vec<String> = Vec::new();
        for item in items {
            match item.kind.trim().to_ascii_lowercase().as_str() {
                "linear" => {
                    if let Ok((_, issue)) = self.get_linear_issue(&item.ref_id, settings).await {
                        let mut lines = vec![
                            format!("### Linear Issue: {} — {}", issue.identifier, issue.title),
                            format!(
                                "Status: {} | Priority: {} | Assignee: {}",
                                issue.status, issue.priority, issue.assignee
                            ),
                        ];
                        if !issue.labels.is_empty() {
                            lines.push(format!("Labels: {}", issue.labels.join(", ")));
                        }
                        if !issue.url.is_empty() {
                            lines.push(format!("URL: {}", issue.url));
                        }
                        if !issue.description.trim().is_empty() {
                            lines.push(format!("\nDescription:\n{}", issue.description.trim()));
                        }
                        if !issue.comments.is_empty() {
                            lines.push("\nComments:".to_string());
                            for c in &issue.comments {
                                lines.push(format!("- [{}] {}: {}", c.created_at, c.author, c.body));
                            }
                        }
                        sections.push(lines.join("\n"));
                    } else {
                        sections.push(format!(
                            "### Linear Issue: {} — {}\n{}",
                            item.ref_id, item.title, item.snippet
                        ));
                    }
                }
                "slack" => {
                    let thread_ts_meta = item
                        .metadata
                        .as_ref()
                        .and_then(|m| m.get("thread_ts"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let (channel_ref, thread_ts) = if let Some((ch, ts)) = item.ref_id.split_once(':')
                    {
                        (ch, Some(ts))
                    } else {
                        (item.ref_id.as_str(), thread_ts_meta.as_deref())
                    };
                    if let Ok((_, ch_id, msgs)) = self
                        .get_slack_history(channel_ref, thread_ts, 30, settings)
                        .await
                    {
                        let mut lines = vec![format!(
                            "### Slack Channel: {} ({}){}",
                            item.title,
                            ch_id,
                            thread_ts
                                .map(|ts| format!(" — thread {ts}"))
                                .unwrap_or_default()
                        )];
                        for m in msgs {
                            lines.push(format!("- [{}] @{}: {}", m.ts, m.user, m.text));
                        }
                        sections.push(lines.join("\n"));
                    } else {
                        sections.push(format!(
                            "### Slack: {} ({})\n{}",
                            item.title, item.ref_id, item.snippet
                        ));
                    }
                }
                "diff" => {
                    if let Some(dir) = workspace_dir {
                        let diff = git_diff::capture_git_diff(dir).await;
                        let mut lines = vec![format!(
                            "### Git Diff ({}): {}",
                            diff.branch.as_deref().unwrap_or("detached"),
                            diff.summary
                        )];
                        if !diff.files.is_empty() {
                            for f in &diff.files {
                                lines.push(format!(
                                    "- [{}] {} (+{}/-{})",
                                    f.status, f.path, f.additions, f.deletions
                                ));
                            }
                        }
                        if !diff.raw_diff.trim().is_empty() {
                            let snippet: String = diff.raw_diff.chars().take(12_000).collect();
                            lines.push(format!("\n```diff\n{snippet}\n```"));
                        }
                        sections.push(lines.join("\n"));
                    } else {
                        sections.push(format!("### Git Diff: {}\n{}", item.title, item.snippet));
                    }
                }
                _ => {
                    sections.push(format!(
                        "### Context ({}): {}\n{}",
                        item.kind, item.title, item.snippet
                    ));
                }
            }
        }
        format!("<attached_context>\n{}\n</attached_context>", sections.join("\n\n"))
    }
}

fn parse_linear_issue_node(node: &Value) -> LinearIssue {
    let labels = node
        .pointer("/labels/nodes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let comments = node
        .pointer("/comments/nodes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| LinearComment {
                    id: c.get("id").and_then(Value::as_str).unwrap_or("").into(),
                    author: c
                        .pointer("/user/name")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown")
                        .into(),
                    body: c.get("body").and_then(Value::as_str).unwrap_or("").into(),
                    created_at: c
                        .get("createdAt")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .into(),
                })
                .collect()
        })
        .unwrap_or_default();

    LinearIssue {
        id: node.get("id").and_then(Value::as_str).unwrap_or("").into(),
        identifier: node
            .get("identifier")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        title: node
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        description: node
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        status: node
            .pointer("/state/name")
            .and_then(Value::as_str)
            .unwrap_or("Unknown")
            .into(),
        priority: node
            .get("priorityLabel")
            .and_then(Value::as_str)
            .unwrap_or("None")
            .into(),
        assignee: node
            .pointer("/assignee/name")
            .and_then(Value::as_str)
            .unwrap_or("Unassigned")
            .into(),
        labels,
        url: node.get("url").and_then(Value::as_str).unwrap_or("").into(),
        comments,
        updated_at: node
            .get("updatedAt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_mock_linear_slack_and_context_prefetch() {
        let ext = ExternalIntegrations::new();
        let mut settings = AppSettings::default();
        settings.mock_integrations = true;

        let (mock, issues) = ext.list_linear_issues(None, None, &settings).await.unwrap();
        assert!(mock);
        assert!(issues.len() >= 4);
        assert!(issues.iter().any(|i| i.identifier == "ENG-101"));

        let (_, eng101) = ext.get_linear_issue("ENG-101", &settings).await.unwrap();
        assert_eq!(eng101.identifier, "ENG-101");
        assert!(!eng101.comments.is_empty());

        let (_, comment) = ext
            .add_linear_comment("ENG-101", "Looks great!", &settings)
            .await
            .unwrap();
        assert_eq!(comment.body, "Looks great!");

        let (_, channels) = ext.list_slack_channels(&settings).await.unwrap();
        assert_eq!(channels.len(), 3);

        let (_, ch_id, msgs) = ext
            .get_slack_history("engineering", None, 20, &settings)
            .await
            .unwrap();
        assert_eq!(ch_id, "C01-ENG");
        assert!(!msgs.is_empty());

        let block = ext
            .fetch_context_prompt_block(
                &[
                    AttachedContextItem {
                        id: "ctx-1".into(),
                        kind: "linear".into(),
                        ref_id: "ENG-101".into(),
                        title: "ENG-101".into(),
                        subtitle: String::new(),
                        url: None,
                        snippet: String::new(),
                        metadata: None,
                    },
                    AttachedContextItem {
                        id: "ctx-2".into(),
                        kind: "slack".into(),
                        ref_id: "C01-ENG:1713000100.000100".into(),
                        title: "#engineering".into(),
                        subtitle: String::new(),
                        url: None,
                        snippet: String::new(),
                        metadata: None,
                    },
                ],
                None,
                &settings,
            )
            .await;
        assert!(block.contains("<attached_context>"));
        assert!(block.contains("ENG-101"));
        assert!(block.contains("Looks great!"));
        assert!(block.contains("1713000100.000100"));
        assert!(block.contains("</attached_context>"));
    }

    #[tokio::test]
    async fn test_mock_browser_capture_writes_png_and_persists() {
        let ext = ExternalIntegrations::new();
        let db = Database::open_in_memory().unwrap();
        let events = EventHub::new();
        let mut settings = AppSettings::default();
        settings.mock_integrations = true;

        let shot = ext
            .capture_browser_screenshot(
                &db,
                &events,
                BrowserCaptureReq {
                    url: "https://example.com".into(),
                    title: Some("Example Page".into()),
                    source_path: None,
                    chat_id: Some("chat-99".into()),
                },
                &settings,
            )
            .await
            .unwrap();
        assert_eq!(shot.page_url, "https://example.com");
        assert!(Path::new(&shot.path).is_file());
        let bytes = std::fs::read(&shot.path).unwrap();
        assert_eq!(&bytes[..4], &[0x89, 0x50, 0x4E, 0x47]);

        let list = db.list_screenshots(Some("chat-99")).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, shot.id);
    }
}
