use crate::models::LinearRepoMapping;
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

pub const DEFAULT_LINEAR_GRAPHQL_URL: &str = "https://api.linear.app/graphql";
const LINEAR_CACHE_TTL: Duration = Duration::from_secs(30);

#[derive(Default)]
struct LinearCacheState {
    workspace: Option<(Instant, String, LinearWorkspaceSnapshot)>,
    recent_issues: Option<(Instant, String, Vec<LinearIssue>)>,
}

static LINEAR_CACHE: OnceLock<RwLock<LinearCacheState>> = OnceLock::new();

fn linear_cache() -> &'static RwLock<LinearCacheState> {
    LINEAR_CACHE.get_or_init(|| RwLock::new(LinearCacheState::default()))
}

pub async fn invalidate_linear_cache() {
    let mut guard = linear_cache().write().await;
    guard.workspace = None;
    guard.recent_issues = None;
}

pub fn looks_like_linear_identifier(q: &str) -> bool {
    let trimmed = q.trim().trim_start_matches('@');
    let Some((prefix, num)) = trimmed.split_once('-') else {
        return false;
    };
    if prefix.is_empty() || prefix.len() > 10 || num.is_empty() || num.len() > 8 {
        return false;
    }
    let mut chars = prefix.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric())
        && num.chars().all(|c| c.is_ascii_digit())
}

pub async fn get_cached_workspace(
    api_key: &str,
    mappings: Vec<LinearRepoMapping>,
) -> Result<LinearWorkspaceSnapshot, String> {
    let key = format_auth_header(api_key);
    if key.is_empty() {
        return Err("Linear API key is not configured".to_string());
    }
    {
        let guard = linear_cache().read().await;
        if let Some((fetched_at, ref cached_key, ref snap)) = guard.workspace {
            if cached_key == &key && fetched_at.elapsed() < LINEAR_CACHE_TTL {
                let mut cloned = snap.clone();
                cloned.mappings = mappings;
                return Ok(cloned);
            }
        }
    }
    let client = LinearClient::new();
    let snap = client.fetch_workspace(&key, mappings.clone()).await?;
    {
        let mut guard = linear_cache().write().await;
        guard.workspace = Some((Instant::now(), key, snap.clone()));
    }
    Ok(snap)
}

pub async fn get_cached_recent_issues(api_key: &str) -> Result<Vec<LinearIssue>, String> {
    let key = format_auth_header(api_key);
    if key.is_empty() {
        return Err("Linear API key is not configured".to_string());
    }
    {
        let guard = linear_cache().read().await;
        if let Some((fetched_at, ref cached_key, ref issues)) = guard.recent_issues {
            if cached_key == &key && fetched_at.elapsed() < LINEAR_CACHE_TTL {
                return Ok(issues.clone());
            }
        }
    }
    let client = LinearClient::new();
    let filter = LinearIssuesFilter {
        limit: Some(50),
        ..Default::default()
    };
    let issues = client.fetch_issues(&key, &filter).await?;
    {
        let mut guard = linear_cache().write().await;
        guard.recent_issues = Some((Instant::now(), key, issues.clone()));
    }
    Ok(issues)
}

pub async fn lookup_issue_by_identifier(
    api_key: &str,
    identifier: &str,
) -> Result<Option<LinearIssue>, String> {
    let normalized = identifier.trim().trim_start_matches('@').to_ascii_uppercase();
    if !looks_like_linear_identifier(&normalized) {
        return Ok(None);
    }
    let client = LinearClient::new();
    client.fetch_issue_summary_by_id(api_key, &normalized).await
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearOrganization {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub url_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearViewer {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearWorkflowState {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
    pub state_type: String, // "triage" | "backlog" | "unstarted" | "started" | "completed" | "canceled"
    #[serde(default)]
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearLabel {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearUser {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default = "default_true")]
    pub active: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearCycle {
    pub id: String,
    pub number: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub starts_at: Option<String>,
    #[serde(default)]
    pub ends_at: Option<String>,
    #[serde(default)]
    pub progress: f64,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub is_future: bool,
    #[serde(default)]
    pub is_past: bool,
    pub team_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearProject {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub progress: f64,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub target_date: Option<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub lead_name: Option<String>,
    #[serde(default)]
    pub team_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearTeam {
    pub id: String,
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub states: Vec<LinearWorkflowState>,
    #[serde(default)]
    pub labels: Vec<LinearLabel>,
    #[serde(default)]
    pub active_cycle_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearReaction {
    pub id: String,
    pub emoji: String,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub user_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearComment {
    pub id: String,
    pub body: String,
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    pub user_name: String,
    #[serde(default)]
    pub user_avatar_url: Option<String>,
    #[serde(default)]
    pub reactions: Vec<LinearReaction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearSubIssue {
    pub id: String,
    pub identifier: String,
    pub title: String,
    #[serde(default)]
    pub priority: i64,
    #[serde(default)]
    pub priority_label: String,
    pub state: Option<LinearWorkflowState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearIssue {
    pub id: String,
    pub identifier: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub priority: i64,
    #[serde(default)]
    pub priority_label: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub branch_name: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    pub state: Option<LinearWorkflowState>,
    pub team_id: String,
    #[serde(default)]
    pub team_key: String,
    #[serde(default)]
    pub team_name: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_name: Option<String>,
    #[serde(default)]
    pub cycle_id: Option<String>,
    #[serde(default)]
    pub cycle_name: Option<String>,
    #[serde(default)]
    pub assignee_id: Option<String>,
    #[serde(default)]
    pub assignee_name: Option<String>,
    #[serde(default)]
    pub assignee_avatar_url: Option<String>,
    #[serde(default)]
    pub creator_id: Option<String>,
    #[serde(default)]
    pub creator_name: Option<String>,
    #[serde(default)]
    pub labels: Vec<LinearLabel>,
    #[serde(default)]
    pub comments_count: usize,
    // Hydrated from Clankers local DB & RunManager
    #[serde(default)]
    pub linked_thread_id: Option<String>,
    #[serde(default)]
    pub linked_thread_stage: Option<String>,
    #[serde(default)]
    pub linked_thread_working: bool,
    #[serde(default)]
    pub linked_worktree_branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearIssueDetail {
    #[serde(flatten)]
    pub issue: LinearIssue,
    #[serde(default)]
    pub comments: Vec<LinearComment>,
    #[serde(default)]
    pub sub_issues: Vec<LinearSubIssue>,
    #[serde(default)]
    pub reactions: Vec<LinearReaction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearNotification {
    pub id: String,
    #[serde(rename = "type")]
    pub notification_type: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub read_at: Option<String>,
    #[serde(default)]
    pub archived_at: Option<String>,
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub actor_name: Option<String>,
    #[serde(default)]
    pub actor_avatar_url: Option<String>,
    #[serde(default)]
    pub issue_id: Option<String>,
    #[serde(default)]
    pub issue_identifier: Option<String>,
    #[serde(default)]
    pub issue_title: Option<String>,
    #[serde(default)]
    pub issue_url: Option<String>,
    #[serde(default)]
    pub issue_state: Option<LinearWorkflowState>,
    #[serde(default)]
    pub comment_id: Option<String>,
    #[serde(default)]
    pub comment_body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinearWorkspaceSnapshot {
    pub connected: bool,
    #[serde(default)]
    pub organization: Option<LinearOrganization>,
    pub viewer: Option<LinearViewer>,
    pub teams: Vec<LinearTeam>,
    pub projects: Vec<LinearProject>,
    pub cycles: Vec<LinearCycle>,
    pub users: Vec<LinearUser>,
    pub mappings: Vec<LinearRepoMapping>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LinearIssuesFilter {
    pub team_id: Option<String>,
    pub project_id: Option<String>,
    pub cycle_id: Option<String>,
    pub assignee: Option<String>, // "me" | user_id
    pub state_type: Option<String>,
    pub q: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateLinearIssueReq {
    pub team_id: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub state_id: Option<String>,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default)]
    pub assignee_id: Option<String>,
    #[serde(default)]
    pub cycle_id: Option<String>,
    #[serde(default)]
    pub label_ids: Option<Vec<String>>,
    #[serde(default)]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateLinearIssueReq {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub state_id: Option<String>,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default)]
    pub assignee_id: Option<Option<String>>,
    #[serde(default)]
    pub project_id: Option<Option<String>>,
    #[serde(default)]
    pub cycle_id: Option<Option<String>>,
    #[serde(default)]
    pub label_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateLinearCommentReq {
    pub body: String,
    #[serde(default)]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateLinearCommentReq {
    pub body: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateLinearReactionReq {
    #[serde(default)]
    pub issue_id: Option<String>,
    #[serde(default)]
    pub comment_id: Option<String>,
    pub emoji: String,
}

pub fn format_auth_header(api_key: &str) -> String {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Linear Personal API keys (`lin_api_...`) are sent raw in the Authorization header.
    // OAuth tokens or pre-formatted Bearer headers are preserved as-is.
    trimmed.to_string()
}

pub fn pick_workflow_state_id(states: &[LinearWorkflowState], target: &str) -> Option<String> {
    let target_norm = target
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '-'], "_");
    let mut sorted: Vec<&LinearWorkflowState> = states.iter().collect();
    sorted.sort_by(|a, b| {
        a.position
            .partial_cmp(&b.position)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    match target_norm.as_str() {
        "started" | "in_progress" => sorted
            .iter()
            .find(|s| {
                s.state_type.eq_ignore_ascii_case("started")
                    && s.name.to_ascii_lowercase().contains("progress")
                    && !s.name.to_ascii_lowercase().contains("review")
            })
            .or_else(|| {
                sorted.iter().find(|s| {
                    s.state_type.eq_ignore_ascii_case("started")
                        && !s.name.to_ascii_lowercase().contains("review")
                })
            })
            .or_else(|| {
                sorted
                    .iter()
                    .find(|s| s.state_type.eq_ignore_ascii_case("started"))
            })
            .map(|s| s.id.clone()),
        "review" | "in_review" => sorted
            .iter()
            .find(|s| {
                s.state_type.eq_ignore_ascii_case("started")
                    && s.name.to_ascii_lowercase().contains("review")
            })
            .or_else(|| {
                sorted
                    .iter()
                    .find(|s| s.name.to_ascii_lowercase().contains("review"))
            })
            .map(|s| s.id.clone()),
        "completed" | "done" => sorted
            .iter()
            .find(|s| s.state_type.eq_ignore_ascii_case("completed"))
            .map(|s| s.id.clone()),
        "todo" | "to_do" | "unstarted" => sorted
            .iter()
            .find(|s| s.state_type.eq_ignore_ascii_case("unstarted"))
            .map(|s| s.id.clone()),
        _ => sorted
            .iter()
            .find(|s| {
                s.state_type.eq_ignore_ascii_case(&target_norm)
                    || s.name
                        .trim()
                        .to_ascii_lowercase()
                        .replace([' ', '-'], "_")
                        == target_norm
            })
            .map(|s| s.id.clone()),
    }
}

pub struct LinearClient {
    http: Client,
    endpoint: String,
}

impl LinearClient {
    pub fn new() -> Self {
        Self::with_endpoint(DEFAULT_LINEAR_GRAPHQL_URL)
    }

    pub fn with_endpoint(endpoint: impl Into<String>) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            http,
            endpoint: endpoint.into(),
        }
    }

    pub async fn graphql(
        &self,
        api_key: &str,
        query: &str,
        variables: Value,
    ) -> Result<Value, String> {
        let auth = format_auth_header(api_key);
        if auth.is_empty() {
            return Err("Linear API key is not configured".to_string());
        }
        let resp = self
            .http
            .post(&self.endpoint)
            .header("Authorization", auth)
            .header("Content-Type", "application/json")
            .json(&json!({
                "query": query,
                "variables": variables
            }))
            .send()
            .await
            .map_err(|e| format!("Linear request failed: {e}"))?;

        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse Linear response (HTTP {status}): {e}"))?;

        if let Some(errors) = body.get("errors").and_then(|e| e.as_array()) {
            if let Some(first) = errors.first() {
                let msg = first
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("Linear GraphQL error");
                return Err(format!("Linear API error: {msg}"));
            }
        }
        if !status.is_success() {
            return Err(format!("Linear API returned HTTP {status}"));
        }

        body.get("data")
            .cloned()
            .ok_or_else(|| "Linear response missing data payload".to_string())
    }

    pub async fn fetch_viewer(&self, api_key: &str) -> Result<LinearViewer, String> {
        const QUERY: &str = r#"
            query Viewer {
                viewer {
                    id
                    name
                    displayName
                    email
                    avatarUrl
                    url
                }
            }
        "#;
        let data = self.graphql(api_key, QUERY, json!({})).await?;
        parse_viewer(data.get("viewer").unwrap_or(&Value::Null))
            .ok_or_else(|| "Could not parse Linear viewer".to_string())
    }

    pub async fn fetch_workspace(
        &self,
        api_key: &str,
        mappings: Vec<LinearRepoMapping>,
    ) -> Result<LinearWorkspaceSnapshot, String> {
        // Split into 3 lightweight parallel queries so each stays well below
        // Linear's 10,000 GraphQL query complexity limit.
        const CORE_QUERY: &str = r#"
            query WorkspaceCore {
                organization {
                    id
                    name
                    urlKey
                }
                viewer {
                    id
                    name
                    displayName
                    email
                    avatarUrl
                    url
                }
                teams(first: 50) {
                    nodes {
                        id
                        key
                        name
                        description
                        color
                        activeCycle { id }
                    }
                }
                users(first: 100) {
                    nodes {
                        id
                        name
                        displayName
                        email
                        avatarUrl
                        url
                        active
                    }
                }
            }
        "#;

        const META_QUERY: &str = r#"
            query WorkspaceMeta {
                workflowStates(first: 200) {
                    nodes {
                        id
                        name
                        color
                        type
                        position
                        team { id }
                    }
                }
                issueLabels(first: 200) {
                    nodes {
                        id
                        name
                        color
                        team { id }
                    }
                }
            }
        "#;

        const WORK_QUERY: &str = r#"
            query WorkspaceProjectsCycles {
                projects(first: 50) {
                    nodes {
                        id
                        name
                        description
                        state
                        progress
                        color
                        icon
                        url
                        targetDate
                        startDate
                        lead { name }
                        teams(first: 5) {
                            nodes { id }
                        }
                    }
                }
                cycles(first: 40) {
                    nodes {
                        id
                        number
                        name
                        startsAt
                        endsAt
                        progress
                        isActive
                        isFuture
                        isPast
                        team { id }
                    }
                }
            }
        "#;

        let (core, meta, work) = tokio::try_join!(
            self.graphql(api_key, CORE_QUERY, json!({})),
            self.graphql(api_key, META_QUERY, json!({})),
            self.graphql(api_key, WORK_QUERY, json!({}))
        )?;

        Ok(parse_workspace_parts(&core, &meta, &work, mappings))
    }

    pub async fn fetch_team_states(
        &self,
        api_key: &str,
        team_id: &str,
    ) -> Result<Vec<LinearWorkflowState>, String> {
        const QUERY: &str = r#"
            query TeamStates($id: String!) {
                team(id: $id) {
                    states(first: 50) {
                        nodes {
                            id
                            name
                            color
                            type
                            position
                        }
                    }
                }
            }
        "#;
        let data = self.graphql(api_key, QUERY, json!({ "id": team_id })).await?;
        let nodes = data
            .pointer("/team/states/nodes")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(nodes.iter().filter_map(parse_workflow_state).collect())
    }

    pub async fn fetch_issues(
        &self,
        api_key: &str,
        filter: &LinearIssuesFilter,
    ) -> Result<Vec<LinearIssue>, String> {
        let mut gql_filter = serde_json::Map::new();
        if let Some(ref team_id) = filter.team_id {
            if !team_id.trim().is_empty() {
                gql_filter.insert("team".into(), json!({ "id": { "eq": team_id.trim() } }));
            }
        }
        if let Some(ref project_id) = filter.project_id {
            if !project_id.trim().is_empty() {
                gql_filter.insert("project".into(), json!({ "id": { "eq": project_id.trim() } }));
            }
        }
        if let Some(ref cycle_id) = filter.cycle_id {
            if !cycle_id.trim().is_empty() {
                gql_filter.insert("cycle".into(), json!({ "id": { "eq": cycle_id.trim() } }));
            }
        }
        if let Some(ref assignee) = filter.assignee {
            let trimmed = assignee.trim();
            if trimmed.eq_ignore_ascii_case("me") {
                gql_filter.insert("assignee".into(), json!({ "isMe": { "eq": true } }));
            } else if !trimmed.is_empty() {
                gql_filter.insert("assignee".into(), json!({ "id": { "eq": trimmed } }));
            }
        }
        if let Some(ref state_type) = filter.state_type {
            let trimmed = state_type.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("all") {
                gql_filter.insert("state".into(), json!({ "type": { "eq": trimmed } }));
            }
        }
        if let Some(ref q) = filter.q {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                gql_filter.insert(
                    "or".into(),
                    json!([
                        { "title": { "containsIgnoreCase": trimmed } },
                        { "description": { "containsIgnoreCase": trimmed } }
                    ]),
                );
            }
        }

        let limit = filter.limit.unwrap_or(50).clamp(1, 60);
        const QUERY: &str = r#"
            query Issues($first: Int!, $filter: IssueFilter) {
                issues(first: $first, filter: $filter, orderBy: updatedAt) {
                    nodes {
                        id
                        identifier
                        title
                        description
                        priority
                        priorityLabel
                        url
                        branchName
                        createdAt
                        updatedAt
                        state { id name color type position }
                        team { id key name }
                        project { id name }
                        cycle { id number name }
                        assignee { id name displayName avatarUrl }
                        creator { id name displayName }
                        labels(first: 5) { nodes { id name color } }
                    }
                }
            }
        "#;

        let filter_val = if gql_filter.is_empty() {
            Value::Null
        } else {
            Value::Object(gql_filter)
        };
        let data = self
            .graphql(
                api_key,
                QUERY,
                json!({
                    "first": limit,
                    "filter": filter_val
                }),
            )
            .await?;

        let nodes = data
            .pointer("/issues/nodes")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(nodes.iter().filter_map(parse_issue).collect())
    }

    pub async fn fetch_issue_summary_by_id(
        &self,
        api_key: &str,
        id_or_identifier: &str,
    ) -> Result<Option<LinearIssue>, String> {
        let trimmed = id_or_identifier.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        const QUERY: &str = r#"
            query IssueSummary($id: String!) {
                issue(id: $id) {
                    id
                    identifier
                    title
                    description
                    priority
                    priorityLabel
                    url
                    branchName
                    createdAt
                    updatedAt
                    state { id name color type position }
                    team { id key name }
                    project { id name }
                    cycle { id number name }
                    assignee { id name displayName avatarUrl }
                    creator { id name displayName }
                    labels(first: 5) { nodes { id name color } }
                }
            }
        "#;
        match self.graphql(api_key, QUERY, json!({ "id": trimmed })).await {
            Ok(data) => Ok(data.get("issue").and_then(parse_issue)),
            Err(e) if e.to_ascii_lowercase().contains("entity not found") => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn fetch_issue_detail(
        &self,
        api_key: &str,
        issue_id: &str,
    ) -> Result<LinearIssueDetail, String> {
        const QUERY: &str = r#"
            query IssueDetail($id: String!) {
                issue(id: $id) {
                    id
                    identifier
                    title
                    description
                    priority
                    priorityLabel
                    url
                    branchName
                    createdAt
                    updatedAt
                    state { id name color type position }
                    team { id key name }
                    project { id name }
                    cycle { id number name }
                    assignee { id name displayName avatarUrl }
                    creator { id name displayName }
                    labels(first: 10) { nodes { id name color } }
                    reactions {
                        id
                        emoji
                        user { id name displayName }
                    }
                    comments(first: 35) {
                        nodes {
                            id
                            body
                            createdAt
                            updatedAt
                            url
                            parent { id }
                            user { id name displayName avatarUrl }
                            reactions {
                                id
                                emoji
                                user { id name displayName }
                            }
                        }
                    }
                    children(first: 25) {
                        nodes {
                            id
                            identifier
                            title
                            priority
                            priorityLabel
                            state { id name color type position }
                        }
                    }
                }
            }
        "#;
        let data = self
            .graphql(api_key, QUERY, json!({ "id": issue_id }))
            .await?;
        parse_issue_detail(data.get("issue").unwrap_or(&Value::Null))
            .ok_or_else(|| format!("Linear issue '{issue_id}' not found"))
    }

    pub async fn create_issue(
        &self,
        api_key: &str,
        req: &CreateLinearIssueReq,
    ) -> Result<LinearIssue, String> {
        if req.team_id.trim().is_empty() {
            return Err("team_id is required".to_string());
        }
        if req.title.trim().is_empty() {
            return Err("title is required".to_string());
        }
        let mut input = serde_json::Map::new();
        input.insert("teamId".into(), json!(req.team_id.trim()));
        input.insert("title".into(), json!(req.title.trim()));
        if let Some(ref desc) = req.description {
            if !desc.trim().is_empty() {
                input.insert("description".into(), json!(desc));
            }
        }
        if let Some(ref pid) = req.project_id {
            if !pid.trim().is_empty() {
                input.insert("projectId".into(), json!(pid.trim()));
            }
        }
        if let Some(ref sid) = req.state_id {
            if !sid.trim().is_empty() {
                input.insert("stateId".into(), json!(sid.trim()));
            }
        }
        if let Some(prio) = req.priority {
            input.insert("priority".into(), json!(prio));
        }
        if let Some(ref aid) = req.assignee_id {
            if !aid.trim().is_empty() {
                input.insert("assigneeId".into(), json!(aid.trim()));
            }
        }
        if let Some(ref cid) = req.cycle_id {
            if !cid.trim().is_empty() {
                input.insert("cycleId".into(), json!(cid.trim()));
            }
        }
        if let Some(ref lids) = req.label_ids {
            if !lids.is_empty() {
                input.insert("labelIds".into(), json!(lids));
            }
        }
        if let Some(ref parent_id) = req.parent_id {
            if !parent_id.trim().is_empty() {
                input.insert("parentId".into(), json!(parent_id.trim()));
            }
        }

        const MUTATION: &str = r#"
            mutation IssueCreate($input: IssueCreateInput!) {
                issueCreate(input: $input) {
                    success
                    issue {
                        id
                        identifier
                        title
                        description
                        priority
                        priorityLabel
                        url
                        branchName
                        createdAt
                        updatedAt
                        state { id name color type position }
                        team { id key name }
                        project { id name }
                        cycle { id number name }
                        assignee { id name displayName avatarUrl }
                        creator { id name displayName }
                        labels(first: 20) { nodes { id name color } }
                        comments(first: 5) { nodes { id } }
                    }
                }
            }
        "#;
        let data = self
            .graphql(api_key, MUTATION, json!({ "input": Value::Object(input) }))
            .await?;
        let issue_val = data
            .pointer("/issueCreate/issue")
            .ok_or_else(|| "Linear issueCreate did not return an issue".to_string())?;
        parse_issue(issue_val).ok_or_else(|| "Failed to parse created Linear issue".to_string())
    }

    pub async fn update_issue(
        &self,
        api_key: &str,
        issue_id: &str,
        req: &UpdateLinearIssueReq,
    ) -> Result<LinearIssue, String> {
        let mut input = serde_json::Map::new();
        if let Some(ref title) = req.title {
            input.insert("title".into(), json!(title.trim()));
        }
        if let Some(ref desc) = req.description {
            input.insert("description".into(), json!(desc));
        }
        if let Some(ref sid) = req.state_id {
            if !sid.trim().is_empty() {
                input.insert("stateId".into(), json!(sid.trim()));
            }
        }
        if let Some(prio) = req.priority {
            input.insert("priority".into(), json!(prio));
        }
        if let Some(ref assignee_opt) = req.assignee_id {
            match assignee_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(aid) => {
                    input.insert("assigneeId".into(), json!(aid));
                }
                None => {
                    input.insert("assigneeId".into(), Value::Null);
                }
            }
        }
        if let Some(ref proj_opt) = req.project_id {
            match proj_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(pid) => {
                    input.insert("projectId".into(), json!(pid));
                }
                None => {
                    input.insert("projectId".into(), Value::Null);
                }
            }
        }
        if let Some(ref cyc_opt) = req.cycle_id {
            match cyc_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(cid) => {
                    input.insert("cycleId".into(), json!(cid));
                }
                None => {
                    input.insert("cycleId".into(), Value::Null);
                }
            }
        }
        if let Some(ref lids) = req.label_ids {
            input.insert("labelIds".into(), json!(lids));
        }

        const MUTATION: &str = r#"
            mutation IssueUpdate($id: String!, $input: IssueUpdateInput!) {
                issueUpdate(id: $id, input: $input) {
                    success
                    issue {
                        id
                        identifier
                        title
                        description
                        priority
                        priorityLabel
                        url
                        branchName
                        createdAt
                        updatedAt
                        state { id name color type position }
                        team { id key name }
                        project { id name }
                        cycle { id number name }
                        assignee { id name displayName avatarUrl }
                        creator { id name displayName }
                        labels(first: 20) { nodes { id name color } }
                        comments(first: 5) { nodes { id } }
                    }
                }
            }
        "#;
        let data = self
            .graphql(
                api_key,
                MUTATION,
                json!({
                    "id": issue_id,
                    "input": Value::Object(input)
                }),
            )
            .await?;
        let issue_val = data
            .pointer("/issueUpdate/issue")
            .ok_or_else(|| "Linear issueUpdate did not return an issue".to_string())?;
        parse_issue(issue_val).ok_or_else(|| "Failed to parse updated Linear issue".to_string())
    }

    pub async fn archive_issue(
        &self,
        api_key: &str,
        issue_id: &str,
        trash: bool,
    ) -> Result<bool, String> {
        let trimmed_id = issue_id.trim();
        if trimmed_id.is_empty() {
            return Err("issue_id is required".to_string());
        }
        const MUTATION: &str = r#"
            mutation IssueArchive($id: String!, $trash: Boolean) {
                issueArchive(id: $id, trash: $trash) {
                    success
                    entity { id archivedAt }
                }
            }
        "#;
        let data = self
            .graphql(
                api_key,
                MUTATION,
                json!({
                    "id": trimmed_id,
                    "trash": trash
                }),
            )
            .await?;
        let success = data
            .pointer("/issueArchive/success")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !success {
            return Err("Linear issueArchive returned success=false".to_string());
        }
        Ok(true)
    }

    pub async fn create_comment(
        &self,
        api_key: &str,
        issue_id: &str,
        body: &str,
        parent_id: Option<&str>,
    ) -> Result<LinearComment, String> {
        let trimmed_issue = issue_id.trim();
        if trimmed_issue.is_empty() {
            return Err("issue_id is required".to_string());
        }
        let trimmed = body.trim();
        if trimmed.is_empty() {
            return Err("Comment body cannot be empty".to_string());
        }
        let mut input = serde_json::Map::new();
        input.insert("issueId".into(), json!(trimmed_issue));
        input.insert("body".into(), json!(trimmed));
        if let Some(pid) = parent_id.map(str::trim).filter(|s| !s.is_empty()) {
            input.insert("parentId".into(), json!(pid));
        }

        const MUTATION: &str = r#"
            mutation CommentCreate($input: CommentCreateInput!) {
                commentCreate(input: $input) {
                    success
                    comment {
                        id
                        body
                        createdAt
                        updatedAt
                        url
                        parent { id }
                        user { id name displayName avatarUrl }
                        reactions {
                            id
                            emoji
                            user { id name displayName }
                        }
                    }
                }
            }
        "#;
        let data = self
            .graphql(api_key, MUTATION, json!({ "input": Value::Object(input) }))
            .await?;
        let comment_val = data
            .pointer("/commentCreate/comment")
            .ok_or_else(|| "Linear commentCreate did not return a comment".to_string())?;
        parse_comment(comment_val).ok_or_else(|| "Failed to parse created Linear comment".to_string())
    }

    pub async fn update_comment(
        &self,
        api_key: &str,
        comment_id: &str,
        body: &str,
    ) -> Result<LinearComment, String> {
        let trimmed_id = comment_id.trim();
        if trimmed_id.is_empty() {
            return Err("comment_id is required".to_string());
        }
        let trimmed_body = body.trim();
        if trimmed_body.is_empty() {
            return Err("Comment body cannot be empty".to_string());
        }
        const MUTATION: &str = r#"
            mutation CommentUpdate($id: String!, $input: CommentUpdateInput!) {
                commentUpdate(id: $id, input: $input) {
                    success
                    comment {
                        id
                        body
                        createdAt
                        updatedAt
                        url
                        parent { id }
                        user { id name displayName avatarUrl }
                        reactions {
                            id
                            emoji
                            user { id name displayName }
                        }
                    }
                }
            }
        "#;
        let data = self
            .graphql(
                api_key,
                MUTATION,
                json!({
                    "id": trimmed_id,
                    "input": { "body": trimmed_body }
                }),
            )
            .await?;
        let comment_val = data
            .pointer("/commentUpdate/comment")
            .ok_or_else(|| "Linear commentUpdate did not return a comment".to_string())?;
        parse_comment(comment_val).ok_or_else(|| "Failed to parse updated Linear comment".to_string())
    }

    pub async fn delete_comment(
        &self,
        api_key: &str,
        comment_id: &str,
    ) -> Result<bool, String> {
        let trimmed_id = comment_id.trim();
        if trimmed_id.is_empty() {
            return Err("comment_id is required".to_string());
        }
        const MUTATION: &str = r#"
            mutation CommentDelete($id: String!) {
                commentDelete(id: $id) {
                    success
                }
            }
        "#;
        let data = self
            .graphql(api_key, MUTATION, json!({ "id": trimmed_id }))
            .await?;
        let success = data
            .pointer("/commentDelete/success")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !success {
            return Err("Linear commentDelete returned success=false".to_string());
        }
        Ok(true)
    }

    pub async fn add_reaction(
        &self,
        api_key: &str,
        req: &CreateLinearReactionReq,
    ) -> Result<LinearReaction, String> {
        let emoji = req.emoji.trim();
        if emoji.is_empty() {
            return Err("emoji is required".to_string());
        }
        let issue_id = req.issue_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let comment_id = req.comment_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let mut input = serde_json::Map::new();
        match (issue_id, comment_id) {
            (Some(iid), None) => {
                input.insert("issueId".into(), json!(iid));
            }
            (None, Some(cid)) => {
                input.insert("commentId".into(), json!(cid));
            }
            (Some(_), Some(_)) => {
                return Err("Provide exactly one of issue_id or comment_id, not both".to_string());
            }
            (None, None) => {
                return Err("Either issue_id or comment_id is required".to_string());
            }
        }
        input.insert("emoji".into(), json!(emoji));

        const MUTATION: &str = r#"
            mutation ReactionCreate($input: ReactionCreateInput!) {
                reactionCreate(input: $input) {
                    success
                    reaction {
                        id
                        emoji
                        user { id name displayName }
                    }
                }
            }
        "#;
        let data = self
            .graphql(api_key, MUTATION, json!({ "input": Value::Object(input) }))
            .await?;
        let reaction_val = data
            .pointer("/reactionCreate/reaction")
            .ok_or_else(|| "Linear reactionCreate did not return a reaction".to_string())?;
        parse_reaction(reaction_val)
            .ok_or_else(|| "Failed to parse created Linear reaction".to_string())
    }

    pub async fn remove_reaction(
        &self,
        api_key: &str,
        reaction_id: &str,
    ) -> Result<bool, String> {
        let trimmed_id = reaction_id.trim();
        if trimmed_id.is_empty() {
            return Err("reaction_id is required".to_string());
        }
        const MUTATION: &str = r#"
            mutation ReactionDelete($id: String!) {
                reactionDelete(id: $id) {
                    success
                }
            }
        "#;
        let data = self
            .graphql(api_key, MUTATION, json!({ "id": trimmed_id }))
            .await?;
        let success = data
            .pointer("/reactionDelete/success")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !success {
            return Err("Linear reactionDelete returned success=false".to_string());
        }
        Ok(true)
    }

    pub async fn fetch_notifications(
        &self,
        api_key: &str,
        limit: Option<usize>,
        include_archived: bool,
    ) -> Result<Vec<LinearNotification>, String> {
        let first = limit.unwrap_or(40).clamp(1, 50);
        const QUERY: &str = r#"
            query Notifications($first: Int!) {
                notifications(first: $first) {
                    nodes {
                        id
                        type
                        category
                        createdAt
                        readAt
                        archivedAt
                        ... on IssueNotification {
                            actor { id name displayName avatarUrl }
                            issue {
                                id
                                identifier
                                title
                                url
                                state { id name color type position }
                            }
                            comment { id body }
                        }
                    }
                }
            }
        "#;
        let data = self
            .graphql(api_key, QUERY, json!({ "first": first }))
            .await?;
        Ok(parse_notifications_data(&data, include_archived))
    }

    pub async fn mark_notification_read(
        &self,
        api_key: &str,
        notification_id: &str,
    ) -> Result<Option<String>, String> {
        let trimmed_id = notification_id.trim();
        if trimmed_id.is_empty() {
            return Err("notification_id is required".to_string());
        }
        let now = Utc::now().to_rfc3339();
        const MUTATION: &str = r#"
            mutation MarkNotificationRead($id: String!, $input: NotificationUpdateInput!) {
                notificationUpdate(id: $id, input: $input) {
                    success
                    notification { id readAt }
                }
            }
        "#;
        let data = self
            .graphql(
                api_key,
                MUTATION,
                json!({
                    "id": trimmed_id,
                    "input": { "readAt": now }
                }),
            )
            .await?;
        let success = data
            .pointer("/notificationUpdate/success")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !success {
            return Err("Linear notificationUpdate returned success=false".to_string());
        }
        let read_at = data
            .pointer("/notificationUpdate/notification/readAt")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or(Some(now));
        Ok(read_at)
    }
}

fn s(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

fn opt_s(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
}

fn parse_organization(v: &Value) -> Option<LinearOrganization> {
    let id = opt_s(v, "id")?;
    Some(LinearOrganization {
        id,
        name: s(v, "name"),
        url_key: s(v, "urlKey"),
    })
}

fn parse_viewer(v: &Value) -> Option<LinearViewer> {
    let id = opt_s(v, "id")?;
    let name = s(v, "name");
    let display_name = opt_s(v, "displayName").unwrap_or_else(|| name.clone());
    Some(LinearViewer {
        id,
        name,
        display_name,
        email: s(v, "email"),
        avatar_url: opt_s(v, "avatarUrl"),
        url: opt_s(v, "url"),
    })
}

fn parse_workflow_state(v: &Value) -> Option<LinearWorkflowState> {
    let id = opt_s(v, "id")?;
    Some(LinearWorkflowState {
        id,
        name: s(v, "name"),
        color: s(v, "color"),
        state_type: opt_s(v, "type").unwrap_or_else(|| "unstarted".to_string()),
        position: v.get("position").and_then(|x| x.as_f64()).unwrap_or(0.0),
    })
}

fn parse_label(v: &Value) -> Option<LinearLabel> {
    let id = opt_s(v, "id")?;
    Some(LinearLabel {
        id,
        name: s(v, "name"),
        color: s(v, "color"),
    })
}

fn parse_user(v: &Value) -> Option<LinearUser> {
    let id = opt_s(v, "id")?;
    let name = s(v, "name");
    let display_name = opt_s(v, "displayName").unwrap_or_else(|| name.clone());
    Some(LinearUser {
        id,
        name,
        display_name,
        email: s(v, "email"),
        avatar_url: opt_s(v, "avatarUrl"),
        url: opt_s(v, "url"),
        active: v.get("active").and_then(|x| x.as_bool()).unwrap_or(true),
    })
}

fn parse_cycle(v: &Value) -> Option<LinearCycle> {
    let id = opt_s(v, "id")?;
    let team_id = v.pointer("/team/id").and_then(|x| x.as_str())?.to_string();
    Some(LinearCycle {
        id,
        number: v.get("number").and_then(|x| x.as_i64()).unwrap_or(0),
        name: opt_s(v, "name"),
        starts_at: opt_s(v, "startsAt"),
        ends_at: opt_s(v, "endsAt"),
        progress: v.get("progress").and_then(|x| x.as_f64()).unwrap_or(0.0),
        is_active: v.get("isActive").and_then(|x| x.as_bool()).unwrap_or(false),
        is_future: v.get("isFuture").and_then(|x| x.as_bool()).unwrap_or(false),
        is_past: v.get("isPast").and_then(|x| x.as_bool()).unwrap_or(false),
        team_id,
    })
}

fn parse_project(v: &Value) -> Option<LinearProject> {
    let id = opt_s(v, "id")?;
    let team_ids: Vec<String> = v
        .pointer("/teams/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| opt_s(t, "id"))
                .collect()
        })
        .unwrap_or_default();
    Some(LinearProject {
        id,
        name: s(v, "name"),
        description: s(v, "description"),
        state: s(v, "state"),
        progress: v.get("progress").and_then(|x| x.as_f64()).unwrap_or(0.0),
        color: opt_s(v, "color"),
        icon: opt_s(v, "icon"),
        url: s(v, "url"),
        target_date: opt_s(v, "targetDate"),
        start_date: opt_s(v, "startDate"),
        lead_name: v
            .pointer("/lead/name")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        team_ids,
    })
}

fn parse_team(v: &Value) -> Option<LinearTeam> {
    let id = opt_s(v, "id")?;
    let mut states: Vec<LinearWorkflowState> = v
        .pointer("/states/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_workflow_state).collect())
        .unwrap_or_default();
    states.sort_by(|a, b| {
        a.position
            .partial_cmp(&b.position)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let labels: Vec<LinearLabel> = v
        .pointer("/labels/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_label).collect())
        .unwrap_or_default();
    let active_cycle_id = v
        .pointer("/activeCycle/id")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    Some(LinearTeam {
        id,
        key: s(v, "key"),
        name: s(v, "name"),
        description: opt_s(v, "description"),
        color: opt_s(v, "color"),
        states,
        labels,
        active_cycle_id,
    })
}

fn parse_reaction(v: &Value) -> Option<LinearReaction> {
    let id = opt_s(v, "id")?;
    let emoji = opt_s(v, "emoji")?;
    let user_id = v
        .pointer("/user/id")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let user_name = v
        .pointer("/user/displayName")
        .or_else(|| v.pointer("/user/name"))
        .and_then(|x| x.as_str())
        .unwrap_or("Linear User")
        .to_string();
    Some(LinearReaction {
        id,
        emoji,
        user_id,
        user_name,
    })
}

fn parse_reactions_list(v: &Value) -> Vec<LinearReaction> {
    // Linear's Comment.reactions and Issue.reactions are flat lists `[Reaction!]!`,
    // with a defensive fallback to `/reactions/nodes` if ever wrapped.
    let arr = v
        .get("reactions")
        .and_then(|x| x.as_array())
        .or_else(|| v.pointer("/reactions/nodes").and_then(|x| x.as_array()));
    arr.map(|items| items.iter().filter_map(parse_reaction).collect())
        .unwrap_or_default()
}

fn parse_comment(v: &Value) -> Option<LinearComment> {
    let id = opt_s(v, "id")?;
    let parent_id = v
        .pointer("/parent/id")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .or_else(|| opt_s(v, "parentId"));
    let user_id = v
        .pointer("/user/id")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let user_name = v
        .pointer("/user/displayName")
        .or_else(|| v.pointer("/user/name"))
        .and_then(|x| x.as_str())
        .unwrap_or("Linear User")
        .to_string();
    let user_avatar_url = v
        .pointer("/user/avatarUrl")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let reactions = parse_reactions_list(v);
    Some(LinearComment {
        id,
        body: s(v, "body"),
        created_at: s(v, "createdAt"),
        updated_at: s(v, "updatedAt"),
        url: opt_s(v, "url"),
        parent_id,
        user_id,
        user_name,
        user_avatar_url,
        reactions,
    })
}

fn parse_sub_issue(v: &Value) -> Option<LinearSubIssue> {
    let id = opt_s(v, "id")?;
    Some(LinearSubIssue {
        id,
        identifier: s(v, "identifier"),
        title: s(v, "title"),
        priority: v.get("priority").and_then(|x| x.as_i64()).unwrap_or(0),
        priority_label: s(v, "priorityLabel"),
        state: v.get("state").and_then(parse_workflow_state),
    })
}

pub fn parse_issue(v: &Value) -> Option<LinearIssue> {
    let id = opt_s(v, "id")?;
    let team_id = v
        .pointer("/team/id")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    let team_key = v
        .pointer("/team/key")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    let team_name = v
        .pointer("/team/name")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    let project_id = v
        .pointer("/project/id")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let project_name = v
        .pointer("/project/name")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let cycle_id = v
        .pointer("/cycle/id")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let cycle_name = v.get("cycle").and_then(|c| {
        opt_s(c, "name").or_else(|| {
            c.get("number")
                .and_then(|n| n.as_i64())
                .map(|n| format!("Cycle {n}"))
        })
    });
    let assignee_id = v
        .pointer("/assignee/id")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let assignee_name = v
        .pointer("/assignee/displayName")
        .or_else(|| v.pointer("/assignee/name"))
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let assignee_avatar_url = v
        .pointer("/assignee/avatarUrl")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let creator_id = v
        .pointer("/creator/id")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let creator_name = v
        .pointer("/creator/displayName")
        .or_else(|| v.pointer("/creator/name"))
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let labels = v
        .pointer("/labels/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_label).collect())
        .unwrap_or_default();
    let comments_count = v
        .pointer("/comments/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.len())
        .unwrap_or(0);

    Some(LinearIssue {
        id,
        identifier: s(v, "identifier"),
        title: s(v, "title"),
        description: s(v, "description"),
        priority: v.get("priority").and_then(|x| x.as_i64()).unwrap_or(0),
        priority_label: s(v, "priorityLabel"),
        url: s(v, "url"),
        branch_name: opt_s(v, "branchName"),
        created_at: s(v, "createdAt"),
        updated_at: s(v, "updatedAt"),
        state: v.get("state").and_then(parse_workflow_state),
        team_id,
        team_key,
        team_name,
        project_id,
        project_name,
        cycle_id,
        cycle_name,
        assignee_id,
        assignee_name,
        assignee_avatar_url,
        creator_id,
        creator_name,
        labels,
        comments_count,
        linked_thread_id: None,
        linked_thread_stage: None,
        linked_thread_working: false,
        linked_worktree_branch: None,
    })
}

pub fn parse_issue_detail(v: &Value) -> Option<LinearIssueDetail> {
    let mut issue = parse_issue(v)?;
    let mut comments: Vec<LinearComment> = v
        .pointer("/comments/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_comment).collect())
        .unwrap_or_default();
    comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    issue.comments_count = comments.len();
    let sub_issues: Vec<LinearSubIssue> = v
        .pointer("/children/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_sub_issue).collect())
        .unwrap_or_default();
    let reactions = parse_reactions_list(v);
    Some(LinearIssueDetail {
        issue,
        comments,
        sub_issues,
        reactions,
    })
}

pub fn parse_notification(v: &Value) -> Option<LinearNotification> {
    let id = opt_s(v, "id")?;
    let actor_id = v
        .pointer("/actor/id")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let actor_name = v
        .pointer("/actor/displayName")
        .or_else(|| v.pointer("/actor/name"))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let actor_avatar_url = v
        .pointer("/actor/avatarUrl")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let issue_id = v
        .pointer("/issue/id")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let issue_identifier = v
        .pointer("/issue/identifier")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let issue_title = v
        .pointer("/issue/title")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let issue_url = v
        .pointer("/issue/url")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let issue_state = v.pointer("/issue/state").and_then(parse_workflow_state);
    let comment_id = v
        .pointer("/comment/id")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);
    let comment_body = v
        .pointer("/comment/body")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string);

    Some(LinearNotification {
        id,
        notification_type: s(v, "type"),
        category: s(v, "category"),
        created_at: s(v, "createdAt"),
        read_at: opt_s(v, "readAt"),
        archived_at: opt_s(v, "archivedAt"),
        actor_id,
        actor_name,
        actor_avatar_url,
        issue_id,
        issue_identifier,
        issue_title,
        issue_url,
        issue_state,
        comment_id,
        comment_body,
    })
}

pub fn parse_notifications_data(data: &Value, include_archived: bool) -> Vec<LinearNotification> {
    data.pointer("/notifications/nodes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(parse_notification)
                .filter(|n| include_archived || n.archived_at.is_none())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_workspace_parts(
    core: &Value,
    meta: &Value,
    work: &Value,
    mappings: Vec<LinearRepoMapping>,
) -> LinearWorkspaceSnapshot {
    let organization = core.get("organization").and_then(parse_organization);
    let viewer = core.get("viewer").and_then(parse_viewer);
    let mut teams: Vec<LinearTeam> = core
        .pointer("/teams/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_team).collect())
        .unwrap_or_default();

    // Attach flat workflowStates grouped by team.id
    if let Some(state_nodes) = meta
        .pointer("/workflowStates/nodes")
        .and_then(|x| x.as_array())
    {
        for node in state_nodes {
            let Some(tid) = node.pointer("/team/id").and_then(|x| x.as_str()) else {
                continue;
            };
            let Some(st) = parse_workflow_state(node) else {
                continue;
            };
            if let Some(team) = teams.iter_mut().find(|t| t.id == tid) {
                if !team.states.iter().any(|existing| existing.id == st.id) {
                    team.states.push(st);
                }
            }
        }
        for team in &mut teams {
            team.states.sort_by(|a, b| {
                a.position
                    .partial_cmp(&b.position)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
    }

    // Attach flat issueLabels (team-scoped or workspace-wide when team is null)
    if let Some(label_nodes) = meta
        .pointer("/issueLabels/nodes")
        .and_then(|x| x.as_array())
    {
        for node in label_nodes {
            let Some(lbl) = parse_label(node) else {
                continue;
            };
            match node.pointer("/team/id").and_then(|x| x.as_str()) {
                Some(tid) => {
                    if let Some(team) = teams.iter_mut().find(|t| t.id == tid) {
                        if !team.labels.iter().any(|existing| existing.id == lbl.id) {
                            team.labels.push(lbl);
                        }
                    }
                }
                None => {
                    for team in &mut teams {
                        if !team.labels.iter().any(|existing| existing.id == lbl.id) {
                            team.labels.push(lbl.clone());
                        }
                    }
                }
            }
        }
    }

    let projects: Vec<LinearProject> = work
        .pointer("/projects/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_project).collect())
        .unwrap_or_default();
    let cycles: Vec<LinearCycle> = work
        .pointer("/cycles/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().filter_map(parse_cycle).collect())
        .unwrap_or_default();
    let users: Vec<LinearUser> = core
        .pointer("/users/nodes")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(parse_user)
                .filter(|u| u.active)
                .collect()
        })
        .unwrap_or_default();

    LinearWorkspaceSnapshot {
        connected: viewer.is_some(),
        organization,
        viewer,
        teams,
        projects,
        cycles,
        users,
        mappings,
        error: None,
    }
}

#[allow(dead_code)]
pub fn parse_workspace_data(
    data: &Value,
    mappings: Vec<LinearRepoMapping>,
) -> LinearWorkspaceSnapshot {
    parse_workspace_parts(data, data, data, mappings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_auth_header() {
        assert_eq!(format_auth_header("  lin_api_abc123  "), "lin_api_abc123");
        assert_eq!(format_auth_header("Bearer oauth_xyz"), "Bearer oauth_xyz");
        assert_eq!(format_auth_header("   "), "");
    }

    #[test]
    fn test_pick_workflow_state_id() {
        let states = vec![
            LinearWorkflowState {
                id: "st-backlog".into(),
                name: "Backlog".into(),
                color: "#999".into(),
                state_type: "backlog".into(),
                position: 0.0,
            },
            LinearWorkflowState {
                id: "st-prog".into(),
                name: "In Progress".into(),
                color: "#f2c94c".into(),
                state_type: "started".into(),
                position: 1.0,
            },
            LinearWorkflowState {
                id: "st-review".into(),
                name: "In Review".into(),
                color: "#5e6ad2".into(),
                state_type: "started".into(),
                position: 2.0,
            },
            LinearWorkflowState {
                id: "st-done".into(),
                name: "Done".into(),
                color: "#26b5ce".into(),
                state_type: "completed".into(),
                position: 3.0,
            },
        ];

        assert_eq!(
            pick_workflow_state_id(&states, "started").as_deref(),
            Some("st-prog")
        );
        assert_eq!(
            pick_workflow_state_id(&states, "In Progress").as_deref(),
            Some("st-prog")
        );
        assert_eq!(
            pick_workflow_state_id(&states, "in-progress").as_deref(),
            Some("st-prog")
        );
        assert_eq!(
            pick_workflow_state_id(&states, "review").as_deref(),
            Some("st-review")
        );
        assert_eq!(
            pick_workflow_state_id(&states, "In Review").as_deref(),
            Some("st-review")
        );
        assert_eq!(
            pick_workflow_state_id(&states, "completed").as_deref(),
            Some("st-done")
        );
        assert_eq!(
            pick_workflow_state_id(&states, "Done").as_deref(),
            Some("st-done")
        );
    }

    #[test]
    fn test_parse_workspace_and_issue_detail() {
        let ws_data = json!({
            "viewer": {
                "id": "u1",
                "name": "Leon",
                "displayName": "Leon",
                "email": "leon@example.com"
            },
            "teams": {
                "nodes": [{
                    "id": "t1",
                    "key": "ENG",
                    "name": "Engineering",
                    "activeCycle": { "id": "c1" },
                    "states": {
                        "nodes": [
                            { "id": "s2", "name": "Done", "color": "#0f0", "type": "completed", "position": 2.0 },
                            { "id": "s1", "name": "In Progress", "color": "#ff0", "type": "started", "position": 1.0 }
                        ]
                    },
                    "labels": {
                        "nodes": [{ "id": "l1", "name": "Bug", "color": "#f00" }]
                    }
                }]
            },
            "projects": {
                "nodes": [{
                    "id": "p1",
                    "name": "Clankers Core",
                    "state": "started",
                    "progress": 0.45,
                    "url": "https://linear.app/acme/project/clankers",
                    "lead": { "name": "Leon" },
                    "teams": { "nodes": [{ "id": "t1" }] }
                }]
            },
            "cycles": {
                "nodes": [{
                    "id": "c1",
                    "number": 14,
                    "name": "Cycle 14",
                    "progress": 0.6,
                    "isActive": true,
                    "isFuture": false,
                    "isPast": false,
                    "team": { "id": "t1" }
                }]
            },
            "users": {
                "nodes": [
                    { "id": "u1", "name": "Leon", "displayName": "Leon", "email": "leon@example.com", "active": true },
                    { "id": "u2", "name": "Inactive", "displayName": "Inactive", "email": "old@example.com", "active": false }
                ]
            }
        });

        let snap = parse_workspace_data(&ws_data, vec![]);
        assert!(snap.connected);
        assert_eq!(snap.teams.len(), 1);
        assert_eq!(snap.teams[0].states[0].id, "s1"); // sorted by position
        assert_eq!(snap.projects.len(), 1);
        assert_eq!(snap.projects[0].team_ids, vec!["t1"]);
        assert_eq!(snap.cycles.len(), 1);
        assert_eq!(snap.users.len(), 1);

        let issue_json = json!({
            "id": "iss-1",
            "identifier": "ENG-101",
            "title": "Build Linear sync",
            "description": "Full two-way sync",
            "priority": 2,
            "priorityLabel": "High",
            "url": "https://linear.app/acme/issue/ENG-101",
            "state": { "id": "s1", "name": "In Progress", "color": "#ff0", "type": "started", "position": 1.0 },
            "team": { "id": "t1", "key": "ENG", "name": "Engineering" },
            "project": { "id": "p1", "name": "Clankers Core" },
            "cycle": { "id": "c1", "number": 14 },
            "assignee": { "id": "u1", "name": "Leon", "displayName": "Leon" },
            "labels": { "nodes": [{ "id": "l1", "name": "Bug", "color": "#f00" }] },
            "comments": {
                "nodes": [{
                    "id": "cm-1",
                    "body": "Looks good",
                    "createdAt": "2026-12-09T10:00:00Z",
                    "updatedAt": "2026-12-09T10:00:00Z",
                    "user": { "name": "Leon", "displayName": "Leon" }
                }]
            },
            "children": {
                "nodes": [{
                    "id": "iss-2",
                    "identifier": "ENG-102",
                    "title": "Add tests",
                    "priority": 3,
                    "priorityLabel": "Medium",
                    "state": { "id": "s1", "name": "In Progress", "color": "#ff0", "type": "started", "position": 1.0 }
                }]
            }
        });
        let detail = parse_issue_detail(&issue_json).unwrap();
        assert_eq!(detail.issue.identifier, "ENG-101");
        assert_eq!(detail.issue.cycle_name.as_deref(), Some("Cycle 14"));
        assert_eq!(detail.comments.len(), 1);
        assert_eq!(detail.sub_issues.len(), 1);
    }

    #[test]
    fn test_parse_workspace_parts_joins_flat_states_and_labels() {
        let core = json!({
            "viewer": { "id": "u1", "name": "Leon", "displayName": "Leon", "email": "leon@example.com" },
            "teams": {
                "nodes": [
                    { "id": "t1", "key": "ENG", "name": "Engineering", "activeCycle": { "id": "c1" } },
                    { "id": "t2", "key": "PROD", "name": "Product" }
                ]
            },
            "users": {
                "nodes": [{ "id": "u1", "name": "Leon", "displayName": "Leon", "email": "leon@example.com", "active": true }]
            }
        });
        let meta = json!({
            "workflowStates": {
                "nodes": [
                    { "id": "s2", "name": "Done", "color": "#0f0", "type": "completed", "position": 2.0, "team": { "id": "t1" } },
                    { "id": "s1", "name": "In Progress", "color": "#ff0", "type": "started", "position": 1.0, "team": { "id": "t1" } }
                ]
            },
            "issueLabels": {
                "nodes": [
                    { "id": "l-team", "name": "Backend", "color": "#00f", "team": { "id": "t1" } },
                    { "id": "l-global", "name": "Urgent", "color": "#f00", "team": null }
                ]
            }
        });
        let work = json!({
            "projects": { "nodes": [] },
            "cycles": { "nodes": [] }
        });

        let snap = parse_workspace_parts(&core, &meta, &work, vec![]);
        assert!(snap.connected);
        assert_eq!(snap.teams.len(), 2);
        assert_eq!(snap.teams[0].states.len(), 2);
        assert_eq!(snap.teams[0].states[0].id, "s1");
        assert_eq!(snap.teams[0].labels.len(), 2);
        assert_eq!(snap.teams[1].labels.len(), 1);
        assert_eq!(snap.teams[1].labels[0].id, "l-global");
    }

    #[test]
    fn test_parse_org_user_urls_creator_threaded_comments_and_reactions() {
        let core = json!({
            "organization": { "id": "org-1", "name": "Acme Corp", "urlKey": "acme" },
            "viewer": {
                "id": "u1",
                "name": "Leon",
                "displayName": "Leon",
                "email": "leon@acme.dev",
                "url": "https://linear.app/acme/profiles/leon"
            },
            "teams": { "nodes": [] },
            "users": {
                "nodes": [
                    {
                        "id": "u1",
                        "name": "Leon",
                        "displayName": "Leon",
                        "email": "leon@acme.dev",
                        "url": "https://linear.app/acme/profiles/leon",
                        "active": true
                    },
                    {
                        "id": "u2",
                        "name": "Maya Lin",
                        "displayName": "maya",
                        "email": "maya@acme.dev",
                        "url": "https://linear.app/acme/profiles/maya",
                        "active": true
                    }
                ]
            }
        });
        let snap = parse_workspace_parts(&core, &json!({}), &json!({}), vec![]);
        let org = snap.organization.expect("organization parsed");
        assert_eq!(org.id, "org-1");
        assert_eq!(org.name, "Acme Corp");
        assert_eq!(org.url_key, "acme");
        assert_eq!(
            snap.viewer.as_ref().and_then(|v| v.url.as_deref()),
            Some("https://linear.app/acme/profiles/leon")
        );
        assert_eq!(
            snap.users[1].url.as_deref(),
            Some("https://linear.app/acme/profiles/maya")
        );

        let issue_json = json!({
            "id": "iss-1",
            "identifier": "ENG-42",
            "title": "Threaded comments + reactions",
            "team": { "id": "t1", "key": "ENG", "name": "Engineering" },
            "creator": { "id": "u2", "name": "Maya Lin", "displayName": "maya" },
            "reactions": [
                { "id": "rx-issue-1", "emoji": "🚀", "user": { "id": "u1", "name": "Leon", "displayName": "Leon" } }
            ],
            "comments": {
                "nodes": [
                    {
                        "id": "cm-reply",
                        "body": "Replying to https://linear.app/acme/profiles/leon",
                        "createdAt": "2026-12-09T11:00:00Z",
                        "updatedAt": "2026-12-09T11:00:00Z",
                        "parent": { "id": "cm-root" },
                        "user": { "id": "u2", "name": "Maya Lin", "displayName": "maya" },
                        "reactions": []
                    },
                    {
                        "id": "cm-root",
                        "body": "Root comment",
                        "createdAt": "2026-12-09T10:00:00Z",
                        "updatedAt": "2026-12-09T10:05:00Z",
                        "parent": null,
                        "user": { "id": "u1", "name": "Leon", "displayName": "Leon" },
                        "reactions": [
                            { "id": "rx-1", "emoji": "+1", "user": { "id": "u2", "name": "Maya Lin", "displayName": "maya" } }
                        ]
                    }
                ]
            },
            "children": { "nodes": [] }
        });
        let detail = parse_issue_detail(&issue_json).unwrap();
        assert_eq!(detail.issue.creator_id.as_deref(), Some("u2"));
        assert_eq!(detail.issue.creator_name.as_deref(), Some("maya"));
        assert_eq!(detail.reactions.len(), 1);
        assert_eq!(detail.reactions[0].emoji, "🚀");
        assert_eq!(detail.comments.len(), 2);
        // Sorted chronologically: cm-root first, then cm-reply
        assert_eq!(detail.comments[0].id, "cm-root");
        assert_eq!(detail.comments[0].parent_id, None);
        assert_eq!(detail.comments[0].user_id.as_deref(), Some("u1"));
        assert_eq!(detail.comments[0].reactions.len(), 1);
        assert_eq!(detail.comments[0].reactions[0].id, "rx-1");
        assert_eq!(detail.comments[0].reactions[0].emoji, "+1");
        assert_eq!(detail.comments[0].reactions[0].user_id.as_deref(), Some("u2"));
        assert_eq!(detail.comments[1].id, "cm-reply");
        assert_eq!(detail.comments[1].parent_id.as_deref(), Some("cm-root"));
        assert_eq!(detail.comments[1].user_id.as_deref(), Some("u2"));
    }

    #[test]
    fn test_parse_notifications_filters_archived_and_serializes_type() {
        let data = json!({
            "notifications": {
                "nodes": [
                    {
                        "id": "notif-1",
                        "type": "issueMention",
                        "category": "mentions",
                        "createdAt": "2026-12-09T12:00:00Z",
                        "readAt": null,
                        "archivedAt": null,
                        "actor": { "id": "u2", "name": "Maya", "displayName": "maya", "avatarUrl": "https://img/maya.png" },
                        "issue": {
                            "id": "iss-1",
                            "identifier": "ENG-42",
                            "title": "Fix auth flow",
                            "url": "https://linear.app/acme/issue/ENG-42",
                            "state": { "id": "s1", "name": "In Progress", "color": "#f2c94c", "type": "started", "position": 1.0 }
                        },
                        "comment": { "id": "cm-1", "body": "Hey @leon check this" }
                    },
                    {
                        "id": "notif-2",
                        "type": "issueAssignedToYou",
                        "category": "assignments",
                        "createdAt": "2026-12-08T12:00:00Z",
                        "readAt": "2026-12-08T13:00:00Z",
                        "archivedAt": "2026-12-08T14:00:00Z",
                        "actor": { "id": "u2", "name": "Maya" },
                        "issue": { "id": "iss-2", "identifier": "ENG-43", "title": "Old issue" }
                    }
                ]
            }
        });

        let active = parse_notifications_data(&data, false);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "notif-1");
        assert_eq!(active[0].notification_type, "issueMention");
        assert_eq!(active[0].actor_name.as_deref(), Some("maya"));
        assert_eq!(active[0].issue_identifier.as_deref(), Some("ENG-42"));
        assert_eq!(active[0].comment_body.as_deref(), Some("Hey @leon check this"));
        assert!(active[0].read_at.is_none());

        let serialized = serde_json::to_value(&active[0]).unwrap();
        assert_eq!(serialized.get("type").and_then(|v| v.as_str()), Some("issueMention"));

        let all = parse_notifications_data(&data, true);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].archived_at.as_deref(), Some("2026-12-08T14:00:00Z"));
    }

    async fn spawn_mock_linear_server() -> (
        String,
        std::sync::Arc<tokio::sync::Mutex<Vec<Value>>>,
    ) {
        use axum::{routing::post, Json, Router};
        use std::sync::Arc;
        use tokio::sync::Mutex;

        let captured: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = captured.clone();

        let app = Router::new().route(
            "/graphql",
            post(move |Json(payload): Json<Value>| {
                let captured = captured_clone.clone();
                async move {
                    let query = payload
                        .get("query")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let vars = payload.get("variables").cloned().unwrap_or(json!({}));
                    captured.lock().await.push(payload);

                    let data = if query.contains("mutation IssueCreate") {
                        json!({
                            "issueCreate": {
                                "success": true,
                                "issue": {
                                    "id": "sub-1",
                                    "identifier": "ENG-109",
                                    "title": vars.pointer("/input/title").and_then(|v| v.as_str()).unwrap_or("Sub"),
                                    "team": { "id": "t1", "key": "ENG", "name": "Engineering" },
                                    "creator": { "id": "u1", "name": "Leon", "displayName": "Leon" },
                                    "labels": { "nodes": [] },
                                    "comments": { "nodes": [] }
                                }
                            }
                        })
                    } else if query.contains("mutation IssueArchive") {
                        json!({
                            "issueArchive": {
                                "success": true,
                                "entity": { "id": vars.get("id").and_then(|v| v.as_str()).unwrap_or(""), "archivedAt": "2026-12-09T22:00:00Z" }
                            }
                        })
                    } else if query.contains("mutation CommentCreate") {
                        let parent_id = vars.pointer("/input/parentId").and_then(|v| v.as_str());
                        json!({
                            "commentCreate": {
                                "success": true,
                                "comment": {
                                    "id": "cm-new",
                                    "body": vars.pointer("/input/body").and_then(|v| v.as_str()).unwrap_or(""),
                                    "createdAt": "2026-12-09T22:00:00Z",
                                    "updatedAt": "2026-12-09T22:00:00Z",
                                    "parent": parent_id.map(|p| json!({ "id": p })).unwrap_or(Value::Null),
                                    "user": { "id": "u1", "name": "Leon", "displayName": "Leon" },
                                    "reactions": []
                                }
                            }
                        })
                    } else if query.contains("mutation CommentUpdate") {
                        json!({
                            "commentUpdate": {
                                "success": true,
                                "comment": {
                                    "id": vars.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                                    "body": vars.pointer("/input/body").and_then(|v| v.as_str()).unwrap_or(""),
                                    "createdAt": "2026-12-09T22:00:00Z",
                                    "updatedAt": "2026-12-09T22:05:00Z",
                                    "parent": null,
                                    "user": { "id": "u1", "name": "Leon", "displayName": "Leon" },
                                    "reactions": []
                                }
                            }
                        })
                    } else if query.contains("mutation CommentDelete") {
                        json!({ "commentDelete": { "success": true } })
                    } else if query.contains("mutation ReactionCreate") {
                        json!({
                            "reactionCreate": {
                                "success": true,
                                "reaction": {
                                    "id": "rx-new",
                                    "emoji": vars.pointer("/input/emoji").and_then(|v| v.as_str()).unwrap_or("👍"),
                                    "user": { "id": "u1", "name": "Leon", "displayName": "Leon" }
                                }
                            }
                        })
                    } else if query.contains("mutation ReactionDelete") {
                        json!({ "reactionDelete": { "success": true } })
                    } else if query.contains("query Notifications") {
                        json!({
                            "notifications": {
                                "nodes": [
                                    {
                                        "id": "n-1",
                                        "type": "issueCommentMention",
                                        "category": "mentions",
                                        "createdAt": "2026-12-09T22:00:00Z",
                                        "readAt": null,
                                        "archivedAt": null,
                                        "actor": { "id": "u2", "name": "Maya", "displayName": "maya" },
                                        "issue": { "id": "iss-1", "identifier": "ENG-42", "title": "Auth fix" },
                                        "comment": { "id": "cm-1", "body": "PTAL" }
                                    }
                                ]
                            }
                        })
                    } else if query.contains("mutation MarkNotificationRead") {
                        json!({
                            "notificationUpdate": {
                                "success": true,
                                "notification": {
                                    "id": vars.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                                    "readAt": vars.pointer("/input/readAt").and_then(|v| v.as_str()).unwrap_or("2026-12-09T22:10:00Z")
                                }
                            }
                        })
                    } else {
                        json!({})
                    };

                    Json(json!({ "data": data }))
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/graphql"), captured)
    }

    #[tokio::test]
    async fn test_linear_mutations_and_notifications_e2e() {
        let (endpoint, captured) = spawn_mock_linear_server().await;
        let client = LinearClient::with_endpoint(endpoint);
        let key = "lin_api_test";

        // 1. Create sub-issue with parent_id
        let sub = client
            .create_issue(
                key,
                &CreateLinearIssueReq {
                    team_id: "t1".into(),
                    title: "Write unit tests".into(),
                    description: None,
                    project_id: None,
                    state_id: None,
                    priority: Some(2),
                    assignee_id: None,
                    cycle_id: None,
                    label_ids: None,
                    parent_id: Some("iss-parent-1".into()),
                },
            )
            .await
            .unwrap();
        assert_eq!(sub.identifier, "ENG-109");
        assert_eq!(sub.creator_id.as_deref(), Some("u1"));

        // 2. Archive issue
        assert!(client.archive_issue(key, "sub-1", false).await.unwrap());

        // 3. Threaded comment reply
        let reply = client
            .create_comment(key, "iss-1", "Looks great!", Some("cm-root-1"))
            .await
            .unwrap();
        assert_eq!(reply.parent_id.as_deref(), Some("cm-root-1"));
        assert_eq!(reply.user_id.as_deref(), Some("u1"));

        // 4. Update comment
        let edited = client
            .update_comment(key, "cm-new", "Edited comment body")
            .await
            .unwrap();
        assert_eq!(edited.body, "Edited comment body");

        // 5. Delete comment
        assert!(client.delete_comment(key, "cm-new").await.unwrap());

        // 6. Add & remove reaction (plus validation checks)
        assert!(client
            .add_reaction(
                key,
                &CreateLinearReactionReq {
                    issue_id: None,
                    comment_id: None,
                    emoji: "👍".into(),
                }
            )
            .await
            .is_err());
        assert!(client
            .add_reaction(
                key,
                &CreateLinearReactionReq {
                    issue_id: Some("iss-1".into()),
                    comment_id: Some("cm-1".into()),
                    emoji: "👍".into(),
                }
            )
            .await
            .is_err());
        let rx = client
            .add_reaction(
                key,
                &CreateLinearReactionReq {
                    issue_id: None,
                    comment_id: Some("cm-root-1".into()),
                    emoji: "🚀".into(),
                },
            )
            .await
            .unwrap();
        assert_eq!(rx.id, "rx-new");
        assert_eq!(rx.emoji, "🚀");
        assert!(client.remove_reaction(key, "rx-new").await.unwrap());

        // 7. Fetch notifications & mark read
        let notifs = client.fetch_notifications(key, Some(40), false).await.unwrap();
        assert_eq!(notifs.len(), 1);
        assert_eq!(notifs[0].issue_identifier.as_deref(), Some("ENG-42"));
        let read_at = client.mark_notification_read(key, "n-1").await.unwrap();
        assert!(read_at.is_some());

        // Verify GraphQL variables sent over the wire
        let requests = captured.lock().await;
        assert_eq!(
            requests[0].pointer("/variables/input/parentId").and_then(|v| v.as_str()),
            Some("iss-parent-1")
        );
        assert_eq!(
            requests[1].pointer("/variables/trash").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(
            requests[2].pointer("/variables/input/parentId").and_then(|v| v.as_str()),
            Some("cm-root-1")
        );
        assert_eq!(
            requests[5].pointer("/variables/input/commentId").and_then(|v| v.as_str()),
            Some("cm-root-1")
        );
        assert_eq!(
            requests[7].pointer("/variables/first").and_then(|v| v.as_u64()),
            Some(40)
        );
    }

    #[test]
    fn test_looks_like_linear_identifier() {
        assert!(looks_like_linear_identifier("ENG-123"));
        assert!(looks_like_linear_identifier("@eng-42"));
        assert!(looks_like_linear_identifier("A1-9"));
        assert!(!looks_like_linear_identifier("ENG"));
        assert!(!looks_like_linear_identifier("123-456"));
        assert!(!looks_like_linear_identifier("ENG-abc"));
        assert!(!looks_like_linear_identifier("auth-refactor"));
        assert!(!looks_like_linear_identifier(""));
    }
}
