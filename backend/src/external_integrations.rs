use crate::db::Database;
use crate::git_diff;
use crate::models::{AppSettings, AttachedContextItem, BrowserScreenshot};
use crate::ws::{EventHub, ServerEvent};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

const PLAYWRIGHT_READY_MARKER: &str = ".chromium-ready";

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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LinearViewer {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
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
    #[serde(default)]
    pub assignee_id: Option<String>,
    #[serde(default)]
    pub assignee_email: Option<String>,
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
    pub installing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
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

fn augmented_path_dirs() -> Vec<PathBuf> {
    let mut dirs_out: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut push_unique = |p: PathBuf| {
        if !p.as_os_str().is_empty() && seen.insert(p.clone()) {
            dirs_out.push(p);
        }
    };

    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            push_unique(dir);
        }
    }

    for sys_dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        push_unique(PathBuf::from(sys_dir));
    }

    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".local/share/vite-plus/bin",
            ".bun/bin",
            ".volta/bin",
            ".local/bin",
            ".asdf/shims",
            ".mise/shims",
            ".local/share/mise/shims",
            ".cargo/bin",
        ] {
            push_unique(home.join(rel));
        }

        // Support nvm-managed Node versions if present.
        let nvm_dir = home.join(".nvm/versions/node");
        if let Ok(entries) = std::fs::read_dir(&nvm_dir) {
            let mut versions: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("bin"))
                .filter(|p| p.is_dir())
                .collect();
            versions.sort();
            if let Some(latest) = versions.pop() {
                push_unique(latest);
            }
        }
    }

    dirs_out
}

pub(crate) fn augmented_path_os() -> OsString {
    let dirs = augmented_path_dirs();
    env::join_paths(dirs).unwrap_or_else(|_| env::var_os("PATH").unwrap_or_default())
}

pub(crate) fn find_executable_in_augmented_path(name: &str) -> Option<PathBuf> {
    for dir in augmented_path_dirs() {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn managed_playwright_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("playwright")
}

fn managed_playwright_binary(data_dir: &Path) -> PathBuf {
    managed_playwright_dir(data_dir)
        .join("node_modules")
        .join(".bin")
        .join("playwright")
}

fn find_playwright_binary(data_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = data_dir {
        let managed_dir = managed_playwright_dir(dir);
        let managed_bin = managed_playwright_binary(dir);
        if managed_bin.is_file() && managed_dir.join(PLAYWRIGHT_READY_MARKER).is_file() {
            return Some(managed_bin);
        }
    }
    if let Some(bin) = find_executable_in_augmented_path("playwright") {
        return Some(bin);
    }
    if let Ok(cwd) = env::current_dir() {
        let local_bin = cwd.join("node_modules").join(".bin").join("playwright");
        if local_bin.is_file() {
            return Some(local_bin);
        }
    }
    None
}

struct AtomicFlagReset(Arc<AtomicBool>);
impl Drop for AtomicFlagReset {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn summarize_command_error(label: &str, out: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let detail = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .or_else(|| stdout.lines().rev().find(|l| !l.trim().is_empty()))
        .map(str::trim)
        .unwrap_or("");
    if detail.is_empty() {
        format!("{label} failed (exit status {})", out.status)
    } else {
        format!("{label} failed: {detail}")
    }
}

#[derive(Clone)]
pub struct ExternalIntegrations {
    http: reqwest::Client,
    linear_graphql_url: String,
    slack_api_base: String,
    data_dir: Option<PathBuf>,
    playwright_installing: Arc<AtomicBool>,
    playwright_last_error: Arc<Mutex<Option<String>>>,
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

    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        let mut s = Self::new();
        s.data_dir = Some(data_dir);
        s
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
            data_dir: None,
            playwright_installing: Arc::new(AtomicBool::new(false)),
            playwright_last_error: Arc::new(Mutex::new(None)),
        }
    }

    pub fn find_playwright_binary(&self) -> Option<PathBuf> {
        find_playwright_binary(self.data_dir.as_deref())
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
        let pw_bin = self.find_playwright_binary();
        let installing = self.playwright_installing.load(Ordering::SeqCst);
        let last_error = self
            .playwright_last_error
            .lock()
            .ok()
            .and_then(|g| g.clone());
        ExternalIntegrationsStatus {
            linear: ExternalServiceStatus {
                configured: linear_key,
            },
            slack: ExternalServiceStatus {
                configured: slack_key,
            },
            browser: BrowserServiceStatus {
                playwright_available: pw_bin.is_some(),
                installing,
                binary_path: pw_bin.map(|p| p.to_string_lossy().to_string()),
                last_error,
            },
        }
    }

    pub async fn install_playwright(
        &self,
        settings: &AppSettings,
    ) -> Result<ExternalIntegrationsStatus, String> {
        if self
            .playwright_installing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("Playwright installation is already in progress.".to_string());
        }
        let _guard = AtomicFlagReset(self.playwright_installing.clone());
        if let Ok(mut err) = self.playwright_last_error.lock() {
            *err = None;
        }

        let result = self.install_playwright_inner().await;
        if let Err(ref e) = result {
            if let Ok(mut err) = self.playwright_last_error.lock() {
                *err = Some(e.clone());
            }
            return Err(e.clone());
        }

        drop(_guard);
        Ok(self.status(settings))
    }

    async fn install_playwright_inner(&self) -> Result<(), String> {
        let base_data_dir = self
            .data_dir
            .clone()
            .or_else(|| dirs::data_dir().map(|d| d.join("Clankers")))
            .ok_or_else(|| "Could not determine application data directory.".to_string())?;
        let pw_dir = managed_playwright_dir(&base_data_dir);
        tokio::fs::create_dir_all(&pw_dir)
            .await
            .map_err(|e| format!("Failed to create Playwright directory: {e}"))?;

        let pkg_json = pw_dir.join("package.json");
        if !pkg_json.is_file() {
            tokio::fs::write(
                &pkg_json,
                "{\"name\":\"clankers-playwright\",\"private\":true}\n",
            )
            .await
            .map_err(|e| format!("Failed to write package.json: {e}"))?;
        }

        let marker = pw_dir.join(PLAYWRIGHT_READY_MARKER);
        let _ = tokio::fs::remove_file(&marker).await;

        let aug_path = augmented_path_os();
        let npm_bin = find_executable_in_augmented_path("npm");
        let bun_bin = find_executable_in_augmented_path("bun");

        let (pkg_mgr, pkg_args): (PathBuf, Vec<&str>) = if let Some(npm) = npm_bin {
            (
                npm,
                vec!["install", "--no-audit", "--no-fund", "playwright"],
            )
        } else if let Some(bun) = bun_bin {
            (bun, vec!["add", "playwright"])
        } else {
            return Err(
                "Could not find npm or bun on PATH. Install Node.js (or Bun) and try again."
                    .to_string(),
            );
        };

        let mut install_cmd = Command::new(&pkg_mgr);
        install_cmd
            .args(&pkg_args)
            .current_dir(&pw_dir)
            .env("PATH", &aug_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let pkg_out = tokio::time::timeout(Duration::from_secs(180), install_cmd.output())
            .await
            .map_err(|_| "Timed out installing playwright package after 180s.".to_string())?
            .map_err(|e| format!("Failed to run {}: {e}", pkg_mgr.display()))?;
        if !pkg_out.status.success() {
            return Err(summarize_command_error("Playwright package install", &pkg_out));
        }

        let pw_bin = managed_playwright_binary(&base_data_dir);
        if !pw_bin.is_file() {
            return Err(format!(
                "Playwright binary was not found at {} after install.",
                pw_bin.display()
            ));
        }

        let mut browser_cmd = Command::new(&pw_bin);
        browser_cmd
            .args(["install", "chromium"])
            .current_dir(&pw_dir)
            .env("PATH", &aug_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let browser_out = tokio::time::timeout(Duration::from_secs(300), browser_cmd.output())
            .await
            .map_err(|_| "Timed out downloading Chromium for Playwright after 300s.".to_string())?
            .map_err(|e| format!("Failed to run playwright install chromium: {e}"))?;
        if !browser_out.status.success() {
            return Err(summarize_command_error(
                "Playwright Chromium install",
                &browser_out,
            ));
        }

        tokio::fs::write(&marker, format!("{}\n", Utc::now().to_rfc3339()))
            .await
            .map_err(|e| format!("Failed to mark Playwright ready: {e}"))?;

        Ok(())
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
        let (_, issues) = self
            .list_linear_issues_with_viewer(query, status, settings)
            .await?;
        Ok(issues)
    }

    pub async fn list_linear_issues_with_viewer(
        &self,
        query: Option<&str>,
        status: Option<&str>,
        settings: &AppSettings,
    ) -> Result<(Option<LinearViewer>, Vec<LinearIssue>), String> {
        let api_key = Self::linear_api_key(settings)
            .ok_or("Linear API key is not configured. Add a Linear API key in Settings → Integrations or set LINEAR_API_KEY.")?;
        let (gql, variables) = build_linear_issues_graphql(query, status);
        let payload = if variables.as_object().is_some_and(|m| !m.is_empty()) {
            json!({ "query": gql, "variables": variables })
        } else {
            json!({ "query": gql })
        };
        let resp = self
            .http
            .post(&self.linear_graphql_url)
            .header("Authorization", api_key)
            .json(&payload)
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
        let viewer = body.pointer("/data/viewer").and_then(|v| {
            let id = v.get("id").and_then(Value::as_str)?.trim().to_string();
            if id.is_empty() {
                return None;
            }
            Some(LinearViewer {
                id,
                name: v
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                email: v
                    .get("email")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            })
        });
        let st = status.unwrap_or("").trim().to_ascii_lowercase();
        let mut seen_ids = std::collections::HashSet::new();
        let mut issues = Vec::new();
        for pointer in [
            "/data/exactIssues/nodes",
            "/data/filteredIssues/nodes",
            "/data/searchIssues/nodes",
            "/data/issues/nodes",
        ] {
            if let Some(nodes) = body.pointer(pointer).and_then(Value::as_array) {
                for node in nodes {
                    let issue = parse_linear_issue_node(node);
                    let dedup_key = if !issue.id.is_empty() {
                        issue.id.clone()
                    } else {
                        issue.identifier.clone()
                    };
                    if !dedup_key.is_empty() && !seen_ids.insert(dedup_key) {
                        continue;
                    }
                    if !st.is_empty() && !issue.status.to_ascii_lowercase().contains(&st) {
                        continue;
                    }
                    issues.push(issue);
                }
            }
        }
        Ok((viewer, issues))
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
            if let Some(pw) = self.find_playwright_binary() {
                let mut cmd = Command::new(&pw);
                cmd.args(["screenshot", &page_url])
                    .arg(&dest)
                    .env("PATH", augmented_path_os())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true);
                match tokio::time::timeout(Duration::from_secs(30), cmd.output()).await {
                    Ok(Ok(out)) if out.status.success() && dest.is_file() => {
                        captured = true;
                    }
                    Ok(Ok(out)) => {
                        eprintln!(
                            "[browser] playwright screenshot failed for {page_url}: {}",
                            summarize_command_error("playwright screenshot", &out)
                        );
                    }
                    Ok(Err(e)) => {
                        eprintln!(
                            "[browser] failed to spawn playwright ({}): {e}",
                            pw.display()
                        );
                    }
                    Err(_) => {
                        eprintln!(
                            "[browser] playwright screenshot timed out after 30s for {page_url}"
                        );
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
        assignee_id: node
            .pointer("/assignee/id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        assignee_email: node
            .pointer("/assignee/email")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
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

const LINEAR_ISSUE_FIELDS: &str = r#"
    id
    identifier
    title
    description
    priorityLabel
    url
    updatedAt
    state { name }
    assignee { id name email }
    labels(first: 10) { nodes { name } }
    comments(first: 10) {
        nodes {
            id
            body
            createdAt
            user { name }
        }
    }
"#;

#[derive(Debug, PartialEq, Eq)]
enum LinearQueryShape<'a> {
    Empty,
    Identifier { team_key: &'a str, number: u64 },
    TeamPrefix { team_key: &'a str },
    Number(u64),
    WordOrTeam(&'a str),
    Text(&'a str),
}

fn is_linear_team_key_candidate(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 10
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric())
}

fn classify_linear_query(q: &str) -> LinearQueryShape<'_> {
    let trimmed = q.trim();
    if trimmed.is_empty() {
        return LinearQueryShape::Empty;
    }
    if let Some((prefix, suffix)) = trimmed.split_once('-') {
        if !suffix.contains('-') && is_linear_team_key_candidate(prefix) {
            if suffix.is_empty() {
                return LinearQueryShape::TeamPrefix { team_key: prefix };
            }
            if suffix.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(number) = suffix.parse::<u64>() {
                    return LinearQueryShape::Identifier {
                        team_key: prefix,
                        number,
                    };
                }
            }
        }
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(number) = trimmed.parse::<u64>() {
            return LinearQueryShape::Number(number);
        }
    }
    if is_linear_team_key_candidate(trimmed) {
        return LinearQueryShape::WordOrTeam(trimmed);
    }
    LinearQueryShape::Text(trimmed)
}

fn combine_linear_filters(a: Option<Value>, b: Option<Value>) -> Option<Value> {
    match (a, b) {
        (None, None) => None,
        (Some(f), None) | (None, Some(f)) => Some(f),
        (Some(fa), Some(fb)) => Some(json!({ "and": [fa, fb] })),
    }
}

fn number_prefix_clauses(num: u64) -> Vec<Value> {
    let mut clauses = vec![json!({ "number": { "eq": num } })];
    if num == 0 {
        return clauses;
    }
    // Match numeric prefixes up to 5-digit issue numbers (e.g. `64` -> 64, 640..649, 6400..6499, 64000..64999).
    let mut pow10: u64 = 10;
    while let (Some(lo), Some(hi)) = (num.checked_mul(pow10), num.checked_add(1).and_then(|n| n.checked_mul(pow10))) {
        if lo > 99_999 {
            break;
        }
        clauses.push(json!({ "number": { "gte": lo, "lt": hi } }));
        match pow10.checked_mul(10) {
            Some(next) => pow10 = next,
            None => break,
        }
    }
    clauses
}

fn build_linear_issues_graphql(query: Option<&str>, status: Option<&str>) -> (String, Value) {
    let q = query.unwrap_or("").trim();
    let st = status.unwrap_or("").trim();
    let status_filter = if st.is_empty() {
        None
    } else {
        Some(json!({ "state": { "name": { "containsIgnoreCase": st } } }))
    };

    match classify_linear_query(q) {
        LinearQueryShape::Empty => {
            if let Some(filter) = status_filter {
                let gql = format!(
                    r#"
                    query ListIssues($filter: IssueFilter) {{
                        viewer {{ id name email }}
                        issues(first: 50, orderBy: updatedAt, filter: $filter) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                    }}
                    "#
                );
                (gql, json!({ "filter": filter }))
            } else {
                let gql = format!(
                    r#"
                    query ListIssues {{
                        viewer {{ id name email }}
                        issues(first: 50, orderBy: updatedAt) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                    }}
                    "#
                );
                (gql, json!({}))
            }
        }
        LinearQueryShape::TeamPrefix { team_key } => {
            let team_filter = json!({ "team": { "key": { "eqIgnoreCase": team_key } } });
            let filter = combine_linear_filters(Some(team_filter), status_filter).unwrap();
            let gql = format!(
                r#"
                query ListIssues($filter: IssueFilter) {{
                    viewer {{ id name email }}
                    issues(first: 50, orderBy: updatedAt, filter: $filter) {{
                        nodes {{ {LINEAR_ISSUE_FIELDS} }}
                    }}
                }}
                "#
            );
            (gql, json!({ "filter": filter }))
        }
        LinearQueryShape::Identifier { team_key, number } => {
            let team_clause = json!({ "team": { "key": { "eqIgnoreCase": team_key } } });
            let exact_filter = combine_linear_filters(
                combine_linear_filters(Some(team_clause.clone()), Some(json!({ "number": { "eq": number } }))),
                status_filter.clone(),
            )
            .unwrap();
            let prefix_clauses = number_prefix_clauses(number);
            let mut vars = serde_json::Map::new();
            vars.insert("term".into(), json!(q));
            vars.insert("exactFilter".into(), exact_filter);

            let (status_decl, status_arg) = if let Some(sf) = status_filter.clone() {
                vars.insert("statusFilter".into(), sf);
                (", $statusFilter: IssueFilter", ", filter: $statusFilter")
            } else {
                ("", "")
            };

            if prefix_clauses.len() > 1 {
                let prefix_filter = combine_linear_filters(
                    combine_linear_filters(Some(team_clause), Some(json!({ "or": prefix_clauses }))),
                    status_filter,
                )
                .unwrap();
                vars.insert("filteredFilter".into(), prefix_filter);
                let gql = format!(
                    r#"
                    query SearchIssues($term: String!, $exactFilter: IssueFilter, $filteredFilter: IssueFilter{status_decl}) {{
                        viewer {{ id name email }}
                        exactIssues: issues(first: 5, filter: $exactFilter) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                        filteredIssues: issues(first: 50, orderBy: updatedAt, filter: $filteredFilter) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                        searchIssues(term: $term, first: 25{status_arg}) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                    }}
                    "#
                );
                (gql, Value::Object(vars))
            } else {
                let gql = format!(
                    r#"
                    query SearchIssues($term: String!, $exactFilter: IssueFilter{status_decl}) {{
                        viewer {{ id name email }}
                        exactIssues: issues(first: 5, filter: $exactFilter) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                        searchIssues(term: $term, first: 25{status_arg}) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                    }}
                    "#
                );
                (gql, Value::Object(vars))
            }
        }
        LinearQueryShape::Number(number) => {
            let exact_filter = combine_linear_filters(
                Some(json!({ "number": { "eq": number } })),
                status_filter.clone(),
            )
            .unwrap();
            let prefix_clauses = number_prefix_clauses(number);
            let mut vars = serde_json::Map::new();
            vars.insert("term".into(), json!(q));
            vars.insert("exactFilter".into(), exact_filter);

            let (status_decl, status_arg) = if let Some(sf) = status_filter.clone() {
                vars.insert("statusFilter".into(), sf);
                (", $statusFilter: IssueFilter", ", filter: $statusFilter")
            } else {
                ("", "")
            };

            if prefix_clauses.len() > 1 {
                let prefix_filter = combine_linear_filters(
                    Some(json!({ "or": prefix_clauses })),
                    status_filter,
                )
                .unwrap();
                vars.insert("filteredFilter".into(), prefix_filter);
                let gql = format!(
                    r#"
                    query SearchIssues($term: String!, $exactFilter: IssueFilter, $filteredFilter: IssueFilter{status_decl}) {{
                        viewer {{ id name email }}
                        exactIssues: issues(first: 10, orderBy: updatedAt, filter: $exactFilter) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                        filteredIssues: issues(first: 50, orderBy: updatedAt, filter: $filteredFilter) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                        searchIssues(term: $term, first: 25{status_arg}) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                    }}
                    "#
                );
                (gql, Value::Object(vars))
            } else {
                let gql = format!(
                    r#"
                    query SearchIssues($term: String!, $exactFilter: IssueFilter{status_decl}) {{
                        viewer {{ id name email }}
                        exactIssues: issues(first: 10, orderBy: updatedAt, filter: $exactFilter) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                        searchIssues(term: $term, first: 25{status_arg}) {{
                            nodes {{ {LINEAR_ISSUE_FIELDS} }}
                        }}
                    }}
                    "#
                );
                (gql, Value::Object(vars))
            }
        }
        LinearQueryShape::WordOrTeam(word) => {
            let filtered_filter = combine_linear_filters(
                Some(json!({
                    "or": [
                        { "team": { "key": { "eqIgnoreCase": word } } },
                        { "title": { "containsIgnoreCase": word } }
                    ]
                })),
                status_filter.clone(),
            )
            .unwrap();
            let mut vars = serde_json::Map::new();
            vars.insert("term".into(), json!(word));
            vars.insert("filteredFilter".into(), filtered_filter);
            let (status_decl, status_arg) = if let Some(sf) = status_filter {
                vars.insert("statusFilter".into(), sf);
                (", $statusFilter: IssueFilter", ", filter: $statusFilter")
            } else {
                ("", "")
            };
            let gql = format!(
                r#"
                query SearchIssues($term: String!, $filteredFilter: IssueFilter{status_decl}) {{
                    viewer {{ id name email }}
                    filteredIssues: issues(first: 25, orderBy: updatedAt, filter: $filteredFilter) {{
                        nodes {{ {LINEAR_ISSUE_FIELDS} }}
                    }}
                    searchIssues(term: $term, first: 50{status_arg}) {{
                        nodes {{ {LINEAR_ISSUE_FIELDS} }}
                    }}
                }}
                "#
            );
            (gql, Value::Object(vars))
        }
        LinearQueryShape::Text(text) => {
            let filtered_filter = combine_linear_filters(
                Some(json!({ "title": { "containsIgnoreCase": text } })),
                status_filter.clone(),
            )
            .unwrap();
            let mut vars = serde_json::Map::new();
            vars.insert("term".into(), json!(text));
            vars.insert("filteredFilter".into(), filtered_filter);
            let (status_decl, status_arg) = if let Some(sf) = status_filter {
                vars.insert("statusFilter".into(), sf);
                (", $statusFilter: IssueFilter", ", filter: $statusFilter")
            } else {
                ("", "")
            };
            let gql = format!(
                r#"
                query SearchIssues($term: String!, $filteredFilter: IssueFilter{status_decl}) {{
                    viewer {{ id name email }}
                    filteredIssues: issues(first: 25, orderBy: updatedAt, filter: $filteredFilter) {{
                        nodes {{ {LINEAR_ISSUE_FIELDS} }}
                    }}
                    searchIssues(term: $term, first: 50{status_arg}) {{
                        nodes {{ {LINEAR_ISSUE_FIELDS} }}
                    }}
                }}
                "#
            );
            (gql, Value::Object(vars))
        }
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
        let ca_644 = json!({
            "id": "lin-ca-644",
            "identifier": "CA-644",
            "title": "Let visitors submit contact requests and receive confirmation",
            "description": "Visitors must be able to submit a contact request from the site.",
            "priorityLabel": "No priority",
            "url": "https://linear.app/test/issue/CA-644",
            "updatedAt": "2026-04-10T10:00:00Z",
            "state": { "name": "In Progress" },
            "assignee": { "name": "Leon" },
            "labels": { "nodes": [{ "name": "website" }] },
            "comments": { "nodes": [] }
        });
        let ca_642 = json!({
            "id": "lin-ca-642",
            "identifier": "CA-642",
            "title": "Add FAQ accordion section",
            "description": "Show expandable answers on landing page.",
            "priorityLabel": "Medium",
            "url": "https://linear.app/test/issue/CA-642",
            "updatedAt": "2026-04-11T10:00:00Z",
            "state": { "name": "Done" },
            "assignee": { "name": "Leon" },
            "labels": { "nodes": [{ "name": "website" }] },
            "comments": { "nodes": [] }
        });
        let all_issues = vec![issue.clone(), ca_642.clone(), ca_644.clone()];

        fn issue_matches_filter(node: &Value, filter: &Value) -> bool {
            let Some(obj) = filter.as_object() else {
                return true;
            };
            if let Some(and_list) = obj.get("and").and_then(Value::as_array) {
                if !and_list.iter().all(|sub| issue_matches_filter(node, sub)) {
                    return false;
                }
            }
            if let Some(or_list) = obj.get("or").and_then(Value::as_array) {
                if !or_list.iter().any(|sub| issue_matches_filter(node, sub)) {
                    return false;
                }
            }
            let ident = node.get("identifier").and_then(Value::as_str).unwrap_or("");
            let (team_key, num_val) = ident
                .split_once('-')
                .map(|(t, n)| (t, n.parse::<u64>().ok()))
                .unwrap_or(("", None));
            if let Some(want_team) = filter
                .pointer("/team/key/eqIgnoreCase")
                .and_then(Value::as_str)
            {
                if !team_key.eq_ignore_ascii_case(want_team) {
                    return false;
                }
            }
            if let Some(num_cmp) = obj.get("number").and_then(Value::as_object) {
                let Some(n) = num_val else { return false };
                if let Some(eq) = num_cmp.get("eq").and_then(Value::as_u64) {
                    if n != eq {
                        return false;
                    }
                }
                if let Some(gte) = num_cmp.get("gte").and_then(Value::as_u64) {
                    if n < gte {
                        return false;
                    }
                }
                if let Some(lt) = num_cmp.get("lt").and_then(Value::as_u64) {
                    if n >= lt {
                        return false;
                    }
                }
            }
            if let Some(want_title) = filter
                .pointer("/title/containsIgnoreCase")
                .and_then(Value::as_str)
            {
                let title = node.get("title").and_then(Value::as_str).unwrap_or("");
                if !title
                    .to_ascii_lowercase()
                    .contains(&want_title.to_ascii_lowercase())
                {
                    return false;
                }
            }
            if let Some(want_state) = filter
                .pointer("/state/name/containsIgnoreCase")
                .and_then(Value::as_str)
            {
                let state_name = node
                    .pointer("/state/name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !state_name
                    .to_ascii_lowercase()
                    .contains(&want_state.to_ascii_lowercase())
                {
                    return false;
                }
            }
            true
        }

        if query.contains("query GetIssue") {
            let id = vars.get("id").and_then(Value::as_str).unwrap_or("");
            if let Some(found) = all_issues.iter().find(|it| {
                it.get("identifier")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.eq_ignore_ascii_case(id))
                    || it
                        .get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(id))
            }) {
                return Json(json!({ "data": { "issue": found } }));
            }
            return Json(json!({ "data": { "issue": Value::Null } }));
        }

        if query.contains("query SearchIssues") {
            let mut data = serde_json::Map::new();
            if let Some(ef) = vars.get("exactFilter") {
                let matched: Vec<Value> = all_issues
                    .iter()
                    .filter(|it| issue_matches_filter(it, ef))
                    .cloned()
                    .collect();
                data.insert("exactIssues".into(), json!({ "nodes": matched }));
            }
            if let Some(ff) = vars.get("filteredFilter") {
                let matched: Vec<Value> = all_issues
                    .iter()
                    .filter(|it| issue_matches_filter(it, ff))
                    .cloned()
                    .collect();
                data.insert("filteredIssues".into(), json!({ "nodes": matched }));
            }
            let term = vars
                .get("term")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let status_filter = vars.get("statusFilter");
            let search_matched: Vec<Value> = all_issues
                .iter()
                .filter(|it| {
                    if let Some(sf) = status_filter {
                        if !issue_matches_filter(it, sf) {
                            return false;
                        }
                    }
                    let ident = it
                        .get("identifier")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let title = it
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let desc = it
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    ident.contains(&term) || title.contains(&term) || desc.contains(&term)
                })
                .cloned()
                .collect();
            data.insert("searchIssues".into(), json!({ "nodes": search_matched }));
            return Json(json!({ "data": Value::Object(data) }));
        }

        if let Some(filter) = vars.get("filter") {
            let matched: Vec<Value> = all_issues
                .iter()
                .filter(|it| issue_matches_filter(it, filter))
                .cloned()
                .collect();
            return Json(json!({ "data": { "issues": { "nodes": matched } } }));
        }

        // Default unfiltered page returns only the most recently updated issue (simulating top-50 window).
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

    #[test]
    fn test_managed_playwright_detection_requires_chromium_marker() {
        let tmp_data = std::env::temp_dir().join(format!("clankers-pw-test-{}", Uuid::new_v4()));
        let bin_path = managed_playwright_binary(&tmp_data);
        std::fs::create_dir_all(bin_path.parent().unwrap()).unwrap();
        std::fs::write(&bin_path, "#!/bin/sh\necho playwright\n").unwrap();

        let ext = ExternalIntegrations::with_data_dir(tmp_data.clone());
        let settings = AppSettings::default();

        // Without .chromium-ready marker, managed install is not considered ready
        assert_ne!(
            ext.find_playwright_binary().as_deref(),
            Some(bin_path.as_path()),
            "partial install without marker should not be selected"
        );

        // With .chromium-ready marker, managed install is preferred and reported ready
        std::fs::write(
            managed_playwright_dir(&tmp_data).join(PLAYWRIGHT_READY_MARKER),
            "ready\n",
        )
        .unwrap();
        assert_eq!(
            ext.find_playwright_binary().as_deref(),
            Some(bin_path.as_path())
        );
        let status = ext.status(&settings);
        assert!(status.browser.playwright_available);
        assert!(!status.browser.installing);
        assert_eq!(
            status.browser.binary_path.as_deref(),
            Some(bin_path.to_string_lossy().as_ref())
        );

        let _ = std::fs::remove_dir_all(&tmp_data);
    }

    #[test]
    fn test_classify_linear_query_and_prefix_ranges() {
        assert_eq!(classify_linear_query("  "), LinearQueryShape::Empty);
        assert_eq!(
            classify_linear_query("ca-644"),
            LinearQueryShape::Identifier {
                team_key: "ca",
                number: 644
            }
        );
        assert_eq!(
            classify_linear_query("CA-"),
            LinearQueryShape::TeamPrefix { team_key: "CA" }
        );
        assert_eq!(classify_linear_query("644"), LinearQueryShape::Number(644));
        assert_eq!(
            classify_linear_query("ca"),
            LinearQueryShape::WordOrTeam("ca")
        );
        assert_eq!(
            classify_linear_query("contact requests"),
            LinearQueryShape::Text("contact requests")
        );

        let clauses_64 = number_prefix_clauses(64);
        assert_eq!(clauses_64.len(), 4);
        assert_eq!(clauses_64[0], json!({ "number": { "eq": 64 } }));
        assert_eq!(clauses_64[1], json!({ "number": { "gte": 640, "lt": 650 } }));
        assert_eq!(clauses_64[2], json!({ "number": { "gte": 6400, "lt": 6500 } }));
        assert_eq!(
            clauses_64[3],
            json!({ "number": { "gte": 64000, "lt": 65000 } })
        );
    }

    #[tokio::test]
    async fn test_linear_filtered_and_narrowed_queries() {
        let (ext, stub_handle) = test_stub::spawn_external_api_stub().await;
        let settings = AppSettings {
            linear_api_key: "lin_test_key".into(),
            ..Default::default()
        };

        // Unfiltered default window only includes ENG-101, not older CA-644 / CA-642.
        let recent = ext.list_linear_issues(None, None, &settings).await.unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].identifier, "ENG-101");

        // Team prefix `ca-` narrows server-side to CA issues outside the default window.
        let ca_team = ext
            .list_linear_issues(Some("ca-"), None, &settings)
            .await
            .unwrap();
        let ca_ids: Vec<&str> = ca_team.iter().map(|i| i.identifier.as_str()).collect();
        assert!(ca_ids.contains(&"CA-644"));
        assert!(ca_ids.contains(&"CA-642"));
        assert!(!ca_ids.contains(&"ENG-101"));

        // Partial identifier prefix `ca-64` matches CA-642 and CA-644 via numeric range filter.
        let ca_64 = ext
            .list_linear_issues(Some("ca-64"), None, &settings)
            .await
            .unwrap();
        let ca_64_ids: Vec<&str> = ca_64.iter().map(|i| i.identifier.as_str()).collect();
        assert!(ca_64_ids.contains(&"CA-644"));
        assert!(ca_64_ids.contains(&"CA-642"));

        // Exact identifier `ca-644` narrows directly to CA-644.
        let ca_644 = ext
            .list_linear_issues(Some("ca-644"), None, &settings)
            .await
            .unwrap();
        assert_eq!(ca_644.len(), 1);
        assert_eq!(ca_644[0].identifier, "CA-644");

        // Pure number `644` also finds CA-644.
        let by_num = ext
            .list_linear_issues(Some("644"), None, &settings)
            .await
            .unwrap();
        assert_eq!(by_num.len(), 1);
        assert_eq!(by_num[0].identifier, "CA-644");

        // Keyword search finds CA-644 by title/description outside the default window.
        let by_word = ext
            .list_linear_issues(Some("contact"), None, &settings)
            .await
            .unwrap();
        assert_eq!(by_word.len(), 1);
        assert_eq!(by_word[0].identifier, "CA-644");

        // Combining query + status filter narrows cleanly.
        let ca_done = ext
            .list_linear_issues(Some("ca-64"), Some("Done"), &settings)
            .await
            .unwrap();
        assert_eq!(ca_done.len(), 1);
        assert_eq!(ca_done[0].identifier, "CA-642");

        stub_handle.abort();
    }
}
