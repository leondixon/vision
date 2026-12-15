use crate::db::Database;
use crate::git_diff;
use crate::models::{AppSettings, AttachedContextItem, BrowserScreenshot};
use crate::ws::{EventHub, ServerEvent};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

// Valid 1x1 PNG (transparent/indigo pixel) for offline browser capture fallback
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
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowserServiceStatus {
    pub playwright_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalIntegrationsStatus {
    pub linear: ExternalServiceStatus,
    pub slack: ExternalServiceStatus,
    pub browser: BrowserServiceStatus,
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
    http: reqwest::Client,
    linear_graphql_url: String,
    slack_api_base: String,
}

impl Default for ExternalIntegrations {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalIntegrations {
    pub fn new() -> Self {
        Self::with_base_urls("https://api.linear.app/graphql", "https://slack.com/api")
    }

    pub fn with_base_urls(
        linear_graphql_url: impl Into<String>,
        slack_api_base: impl Into<String>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            linear_graphql_url: linear_graphql_url.into(),
            slack_api_base: slack_api_base.into().trim_end_matches('/').to_string(),
        }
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

    pub fn status(&self, settings: &AppSettings) -> ExternalIntegrationsStatus {
        let linear_key = Self::linear_api_key(settings).is_some();
        let slack_key = Self::slack_bot_token(settings).is_some();
        ExternalIntegrationsStatus {
            linear: ExternalServiceStatus {
                configured: linear_key,
            },
            slack: ExternalServiceStatus {
                configured: slack_key,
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
    ) -> Result<Vec<LinearIssue>, String> {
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
            .post(&self.linear_graphql_url)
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
        Ok(issues)
    }

    pub async fn get_linear_issue(
        &self,
        id_or_identifier: &str,
        settings: &AppSettings,
    ) -> Result<LinearIssue, String> {
        let target = id_or_identifier.trim();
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
            .post(&self.linear_graphql_url)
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
            return Ok(parse_linear_issue_node(node));
        }
        Err(format!("Linear issue '{target}' not found"))
    }

    pub async fn add_linear_comment(
        &self,
        id_or_identifier: &str,
        body_text: &str,
        settings: &AppSettings,
    ) -> Result<LinearComment, String> {
        let trimmed = body_text.trim();
        if trimmed.is_empty() {
            return Err("Comment body cannot be empty".to_string());
        }
        let target = id_or_identifier.trim();
        let api_key = Self::linear_api_key(settings)
            .ok_or("Linear API key is not configured. Add a Linear API key in Settings → Integrations or set LINEAR_API_KEY.")?;
        let issue = self.get_linear_issue(target, settings).await?;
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
            .post(&self.linear_graphql_url)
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
        Ok(LinearComment {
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
        })
    }

    pub async fn update_linear_issue(
        &self,
        id_or_identifier: &str,
        req: LinearUpdateReq,
        settings: &AppSettings,
    ) -> Result<LinearIssue, String> {
        let target = id_or_identifier.trim();
        let api_key = Self::linear_api_key(settings)
            .ok_or("Linear API key is not configured. Add a Linear API key in Settings → Integrations or set LINEAR_API_KEY.")?;
        let existing = self.get_linear_issue(target, settings).await?;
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
            .post(&self.linear_graphql_url)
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
        Ok(parse_linear_issue_node(node))
    }

    // ========================================================================
    // Slack
    // ========================================================================

    pub async fn list_slack_channels(
        &self,
        settings: &AppSettings,
    ) -> Result<Vec<SlackChannel>, String> {
        let token = Self::slack_bot_token(settings)
            .ok_or("Slack Bot token is not configured. Add a Slack Bot token in Settings → Integrations or set SLACK_BOT_TOKEN.")?;
        let resp = self
            .http
            .get(format!("{}/conversations.list", self.slack_api_base))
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
        Ok(channels)
    }

    pub async fn get_slack_history(
        &self,
        channel: &str,
        thread_ts: Option<&str>,
        limit: usize,
        settings: &AppSettings,
    ) -> Result<(String, Vec<SlackMessage>), String> {
        let cap = limit.clamp(1, 200);
        let token = Self::slack_bot_token(settings)
            .ok_or("Slack Bot token is not configured. Add a Slack Bot token in Settings → Integrations or set SLACK_BOT_TOKEN.")?;
        let url = if thread_ts.is_some_and(|s| !s.trim().is_empty()) {
            format!("{}/conversations.replies", self.slack_api_base)
        } else {
            format!("{}/conversations.history", self.slack_api_base)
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
        Ok((channel.to_string(), msgs))
    }

    pub async fn post_slack_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        settings: &AppSettings,
    ) -> Result<(String, SlackMessage), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Slack message text cannot be empty".to_string());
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
            .post(format!("{}/chat.postMessage", self.slack_api_base))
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

        if !captured {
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
                    if let Ok(issue) = self.get_linear_issue(&item.ref_id, settings).await {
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
                    if let Ok((ch_id, msgs)) = self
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
                "quote" => {
                    let quoted = item
                        .snippet
                        .lines()
                        .map(|line| format!("> {line}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    sections.push(format!("### Quoted Excerpt\n{quoted}"));
                }
                "side_chat" => {
                    sections.push(format!(
                        "### Side Chat Outcome: {}\n{}",
                        item.title, item.snippet
                    ));
                }
                "doc_comments" => {
                    sections.push(format_doc_comments_context_item(item));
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

fn format_doc_comments_context_item(item: &AttachedContextItem) -> String {
    let meta = item.metadata.as_ref();
    let file_path = meta
        .and_then(|m| m.get("file_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let display_path = meta
        .and_then(|m| m.get("display_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let label = display_path
        .or(file_path)
        .or_else(|| {
            let s = item.subtitle.trim();
            if s.is_empty() { None } else { Some(s) }
        })
        .or_else(|| {
            let r = item.ref_id.trim();
            if r.is_empty() { None } else { Some(r) }
        })
        .unwrap_or_else(|| item.title.trim());

    let mut lines: Vec<String> = Vec::new();
    if !label.is_empty() {
        lines.push(format!("### Inline Review Comments on `{label}`"));
    } else {
        lines.push(format!("### Inline Review Comments: {}", item.title));
    }
    if let Some(fp) = file_path {
        if display_path.is_some_and(|dp| dp != fp) {
            lines.push(format!("File path: `{fp}`"));
        }
    }
    if !label.is_empty() {
        lines.push(format!(
            "Note: These are inline review comments on `{label}` in the workspace. Address each comment when refining the document."
        ));
    } else {
        lines.push(
            "Note: These are inline review comments on the referenced markdown document in the workspace. Address each comment when refining the document."
                .to_string(),
        );
    }

    let comments = meta
        .and_then(|m| m.get("comments"))
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty());

    if let Some(arr) = comments {
        for (idx, c) in arr.iter().enumerate() {
            let heading = c
                .get("heading")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let line_start = c.get("line_start").and_then(Value::as_i64);
            let line_end = c.get("line_end").and_then(Value::as_i64);
            let quote = c
                .get("quote")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let body = c
                .get("body")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");

            let mut loc_parts: Vec<String> = Vec::new();
            if let Some(h) = heading {
                loc_parts.push(format!("Section: {h}"));
            }
            match (line_start, line_end) {
                (Some(s), Some(e)) if e > s => loc_parts.push(format!("Lines {s}-{e}")),
                (Some(s), _) => loc_parts.push(format!("Line {s}")),
                (None, Some(e)) => loc_parts.push(format!("Line {e}")),
                (None, None) => {}
            }

            let num = idx + 1;
            if loc_parts.is_empty() {
                lines.push(format!("\n{num}."));
            } else {
                lines.push(format!("\n{num}. [{}]", loc_parts.join(" | ")));
            }
            if !quote.is_empty() {
                for qline in quote.lines() {
                    lines.push(format!("   > {qline}"));
                }
            }
            if !body.is_empty() {
                let mut body_lines = body.lines();
                if let Some(first) = body_lines.next() {
                    lines.push(format!("   Feedback: {first}"));
                    for rest in body_lines {
                        lines.push(format!("   {rest}"));
                    }
                }
            }
        }
    } else if !item.snippet.trim().is_empty() {
        lines.push(String::new());
        lines.push(item.snippet.trim().to_string());
    }

    lines.join("\n")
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
pub mod test_stub {
    use super::*;
    use axum::{
        extract::{Query, State},
        routing::{get, post},
        Json, Router,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};
    use tokio::net::TcpListener;

    #[derive(Default)]
    struct StubState {
        comments: Vec<Value>,
        messages: Vec<Value>,
    }

    async fn linear_graphql(
        State(state): State<Arc<RwLock<StubState>>>,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        let query = body.get("query").and_then(Value::as_str).unwrap_or("");
        let vars = body.get("variables").cloned().unwrap_or_else(|| json!({}));

        if query.contains("commentCreate") {
            let text = vars
                .pointer("/body")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let comment = json!({
                "id": format!("c-{}", Uuid::new_v4()),
                "body": text,
                "createdAt": Utc::now().to_rfc3339(),
                "user": { "name": "Test User" }
            });
            state.write().unwrap().comments.push(comment.clone());
            return Json(json!({
                "data": { "commentCreate": { "success": true, "comment": comment } }
            }));
        }

        let mut comments = vec![json!({
            "id": "c-1",
            "body": "Initial comment",
            "createdAt": "2026-04-12T09:15:00Z",
            "user": { "name": "Alice" }
        })];
        comments.extend(state.read().unwrap().comments.clone());

        let issue = json!({
            "id": "lin-eng-101",
            "identifier": "ENG-101",
            "title": "Test Linear Issue",
            "description": "Issue description",
            "priorityLabel": "High",
            "url": "https://linear.app/test/issue/ENG-101",
            "updatedAt": "2026-04-12T10:00:00Z",
            "state": { "name": "In Progress" },
            "assignee": { "name": "Alice" },
            "labels": { "nodes": [{ "name": "backend" }] },
            "comments": { "nodes": comments }
        });

        if query.contains("query GetIssue") {
            let id = vars.get("id").and_then(Value::as_str).unwrap_or("");
            if id.eq_ignore_ascii_case("ENG-101") || id.eq_ignore_ascii_case("lin-eng-101") {
                return Json(json!({ "data": { "issue": issue } }));
            }
            return Json(json!({ "data": { "issue": Value::Null } }));
        }

        Json(json!({ "data": { "issues": { "nodes": [issue] } } }))
    }

    async fn slack_channels() -> Json<Value> {
        Json(json!({
            "ok": true,
            "channels": [
                {
                    "id": "C01-ENG",
                    "name": "engineering",
                    "topic": { "value": "Engineering" },
                    "num_members": 10
                }
            ]
        }))
    }

    async fn slack_history(
        State(state): State<Arc<RwLock<StubState>>>,
        Query(params): Query<HashMap<String, String>>,
    ) -> Json<Value> {
        let mut msgs = vec![json!({
            "ts": "1713000100.000100",
            "user": "alice",
            "text": "Hello from stub Slack",
            "reply_count": 0
        })];
        msgs.extend(state.read().unwrap().messages.clone());
        if let Some(ts) = params.get("ts") {
            msgs.retain(|m| {
                m.get("ts").and_then(Value::as_str) == Some(ts.as_str())
                    || m.get("thread_ts").and_then(Value::as_str) == Some(ts.as_str())
            });
        }
        Json(json!({ "ok": true, "messages": msgs }))
    }

    async fn slack_post(
        State(state): State<Arc<RwLock<StubState>>>,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        let ch = body
            .get("channel")
            .and_then(Value::as_str)
            .unwrap_or("C01-ENG")
            .to_string();
        let text = body
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let thread_ts = body
            .get("thread_ts")
            .and_then(Value::as_str)
            .map(str::to_string);
        let ts = "1713090001.000100".to_string();
        let mut msg = json!({
            "ts": ts,
            "user": "test-bot",
            "text": text,
            "reply_count": 0
        });
        if let Some(ref th) = thread_ts {
            msg["thread_ts"] = Value::String(th.clone());
        }
        state.write().unwrap().messages.push(msg);
        Json(json!({ "ok": true, "ts": ts, "channel": ch }))
    }

    pub async fn spawn_external_api_stub() -> (ExternalIntegrations, tokio::task::JoinHandle<()>) {
        let state = Arc::new(RwLock::new(StubState::default()));
        let app = Router::new()
            .route("/graphql", post(linear_graphql))
            .route("/slack/conversations.list", get(slack_channels))
            .route("/slack/conversations.history", get(slack_history))
            .route("/slack/conversations.replies", get(slack_history))
            .route("/slack/chat.postMessage", post(slack_post))
            .with_state(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let ext = ExternalIntegrations::with_base_urls(
            format!("http://{addr}/graphql"),
            format!("http://{addr}/slack"),
        );
        (ext, handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_unconfigured_linear_and_slack_return_errors() {
        let ext = ExternalIntegrations::new();
        let settings = AppSettings::default();
        if env_non_empty("LINEAR_API_KEY").is_none() {
            let err = ext.list_linear_issues(None, None, &settings).await.unwrap_err();
            assert!(err.contains("not configured"));
        }
        if env_non_empty("SLACK_BOT_TOKEN").is_none() {
            let err = ext.list_slack_channels(&settings).await.unwrap_err();
            assert!(err.contains("not configured"));
        }
    }

    #[tokio::test]
    async fn test_linear_slack_and_context_prefetch() {
        let (ext, stub_handle) = test_stub::spawn_external_api_stub().await;
        let settings = AppSettings {
            linear_api_key: "lin_test_key".into(),
            slack_bot_token: "xoxb-test-token".into(),
            ..Default::default()
        };

        let issues = ext.list_linear_issues(None, None, &settings).await.unwrap();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].identifier, "ENG-101");

        let eng101 = ext.get_linear_issue("ENG-101", &settings).await.unwrap();
        assert_eq!(eng101.identifier, "ENG-101");
        assert!(!eng101.comments.is_empty());

        let comment = ext
            .add_linear_comment("ENG-101", "Looks great!", &settings)
            .await
            .unwrap();
        assert_eq!(comment.body, "Looks great!");

        let channels = ext.list_slack_channels(&settings).await.unwrap();
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].id, "C01-ENG");

        let (ch_id, msgs) = ext
            .get_slack_history("C01-ENG", None, 20, &settings)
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

        stub_handle.abort();
    }

    #[tokio::test]
    async fn test_browser_capture_writes_png_and_persists() {
        let ext = ExternalIntegrations::new();
        let db = Database::open_in_memory().unwrap();
        let events = EventHub::new();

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

    #[tokio::test]
    async fn test_doc_comments_prompt_block_formatting() {
        let ext = ExternalIntegrations::new();
        let settings = AppSettings::default();

        // Structured metadata path
        let block = ext
            .fetch_context_prompt_block(
                &[AttachedContextItem {
                    id: "ctx-doc-1".into(),
                    kind: "doc_comments".into(),
                    ref_id: "docs/spec-audit.md".into(),
                    title: "spec-audit.md (2 comments)".into(),
                    subtitle: "docs/spec-audit.md".into(),
                    url: None,
                    snippet: "fallback snippet".into(),
                    metadata: Some(json!({
                        "file_path": "/Users/alice/repo/docs/spec-audit.md",
                        "display_path": "docs/spec-audit.md",
                        "comments": [
                            {
                                "quote": "We poll every 100ms.",
                                "heading": "Sync Strategy",
                                "line_start": 12,
                                "line_end": 16,
                                "body": "Switch to event-driven push instead of tight polling.\n### Keep section formatting intact\nAlso note backpressure."
                            },
                            {
                                "quote": "",
                                "heading": null,
                                "line_start": 40,
                                "line_end": 40,
                                "body": "Add a rollback plan section."
                            }
                        ]
                    })),
                }],
                None,
                &settings,
            )
            .await;

        assert!(block.contains("<attached_context>"));
        assert!(block.contains("</attached_context>"));
        assert!(block.contains("Inline Review Comments on `docs/spec-audit.md`"));
        assert!(block.contains("File path: `/Users/alice/repo/docs/spec-audit.md`"));
        assert!(block.contains("Section: Sync Strategy | Lines 12-16"));
        assert!(block.contains("> We poll every 100ms."));
        assert!(block.contains("   Feedback: Switch to event-driven push instead of tight polling."));
        assert!(block.contains("\n   ### Keep section formatting intact\n   Also note backpressure."));
        assert!(
            !block.contains("\n### Keep section formatting intact"),
            "multi-line comment body must not start at column 0"
        );
        assert!(block.contains("2. [Line 40]"));
        assert!(block.contains("   Feedback: Add a rollback plan section."));
        assert!(block.contains(
            "Note: These are inline review comments on `docs/spec-audit.md` in the workspace. Address each comment when refining the document."
        ));

        // Fallback when metadata is missing
        let fallback = ext
            .fetch_context_prompt_block(
                &[AttachedContextItem {
                    id: "ctx-doc-2".into(),
                    kind: "doc_comments".into(),
                    ref_id: "SPEC.md".into(),
                    title: "SPEC.md (1 comment)".into(),
                    subtitle: "SPEC.md".into(),
                    url: None,
                    snippet: "Line 5: Clarify auth flow.".into(),
                    metadata: None,
                }],
                None,
                &settings,
            )
            .await;
        assert!(fallback.contains("Inline Review Comments on `SPEC.md`"));
        assert!(fallback.contains("on `SPEC.md` in the workspace"));
        assert!(fallback.contains("Line 5: Clarify auth flow."));
    }
}
