pub mod acp;
pub mod agy;
pub mod claude;
pub mod cursor;
pub mod mock;

use crate::agent_registry::{self, AgentRegistry};
use crate::mcp_registry::McpRegistry;
use crate::models::AppSettings;
use crate::swarm::types::{
    BackendKind, MemberActivity, ModelFamily, ModelInfo, ModelsResponse, QuotaPoolStatus,
    TokenUsage,
};
use chrono::Utc;
use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

#[derive(Debug, Clone)]
pub struct TurnRequest {
    pub swarm_id: String,
    pub clankers_api_url: String,
    pub session_token: Option<String>,
    pub member_name: String,
    pub backend: BackendKind,
    pub model: String,
    pub effort: Option<String>,
    pub workspace_path: String,
    pub session_id: Option<String>,
    pub fork_session: bool,
    pub prompt: String,
}

#[derive(Debug, Clone, Default)]
pub struct TurnResult {
    pub session_id: Option<String>,
    pub response_text: String,
    pub usage: TokenUsage,
    pub quota_exhausted: bool,
    pub error: Option<String>,
    pub rate_limit_note: Option<String>,
}

pub type ActivityCallback = Arc<dyn Fn(MemberActivity) + Send + Sync>;
pub type QuotaCallback = Arc<dyn Fn(String, String) + Send + Sync>;

#[derive(Clone, Default)]
pub struct RunningProcesses {
    inner: Arc<Mutex<HashMap<String, i32>>>,
}

impl RunningProcesses {
    pub fn register(&self, member: &str, pgid: i32) {
        self.inner.lock().unwrap().insert(member.to_string(), pgid);
    }

    pub fn unregister(&self, member: &str) {
        self.inner.lock().unwrap().remove(member);
    }

    pub fn kill_member(&self, member: &str) {
        if let Some(pgid) = self.inner.lock().unwrap().remove(member) {
            kill_pgid(pgid);
        }
    }

    pub fn kill_all(&self) {
        let pgids: Vec<i32> = self.inner.lock().unwrap().drain().map(|(_, p)| p).collect();
        for pgid in pgids {
            kill_pgid(pgid);
        }
    }
}

pub fn kill_pgid(pgid: i32) {
    if pgid <= 0 {
        return;
    }
    unsafe {
        libc::killpg(pgid, libc::SIGTERM);
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        unsafe {
            if libc::killpg(pgid, 0) == 0 {
                libc::killpg(pgid, libc::SIGKILL);
            }
        }
    });
}

pub async fn run_turn(
    req: TurnRequest,
    procs: RunningProcesses,
    cancel_rx: oneshot::Receiver<()>,
    on_activity: ActivityCallback,
    on_quota: QuotaCallback,
    agents: Option<AgentRegistry>,
    mcp: Option<McpRegistry>,
    settings: AppSettings,
) -> TurnResult {
    match req.backend {
        BackendKind::Claude | BackendKind::Agy => {
            acp::run_acp_turn(
                req,
                procs,
                cancel_rx,
                on_activity,
                on_quota,
                agents,
                mcp,
                settings,
            )
            .await
        }
        BackendKind::Cursor => {
            cursor::run_cursor_turn(req, procs, cancel_rx, on_activity, on_quota).await
        }
        BackendKind::Mock => mock::run_mock_turn(req, on_activity).await,
    }
}

pub fn build_worker_envs(req: &TurnRequest) -> Vec<(String, String)> {
    let mut envs = vec![
        ("CLANKERS_API_URL".to_string(), req.clankers_api_url.clone()),
        ("CLANKERS_CLANK_ID".to_string(), req.swarm_id.clone()),
        (
            "CLANKERS_CLANK_MEMBER".to_string(),
            req.member_name.clone(),
        ),
        ("CLANKERS_SWARM_ID".to_string(), req.swarm_id.clone()),
        (
            "CLANKERS_SWARM_MEMBER".to_string(),
            req.member_name.clone(),
        ),
    ];
    if let Some(ref tok) = req.session_token {
        envs.push(("CLANKERS_SESSION_TOKEN".to_string(), tok.clone()));
    }
    if let Some(cli_dir) = agent_registry::resolve_clankers_cli_dir() {
        let current_path = std::env::var("PATH").unwrap_or_default();
        let merged = if current_path.is_empty() {
            cli_dir.to_string_lossy().to_string()
        } else {
            format!("{}:{}", cli_dir.display(), current_path)
        };
        envs.push(("PATH".to_string(), merged));
    }
    envs
}

pub async fn spawn_streaming_command<F>(
    program: &str,
    args: &[String],
    cwd: &str,
    envs: &[(String, String)],
    member_name: &str,
    procs: RunningProcesses,
    mut cancel_rx: oneshot::Receiver<()>,
    mut on_line: F,
) -> Result<(i32, String), String>
where
    F: FnMut(&str),
{
    let mut std_cmd = std::process::Command::new(program);
    std_cmd
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        std_cmd.env(k, v);
    }
    unsafe {
        std_cmd.pre_exec(|| {
            libc::setpgid(0, 0);
            Ok(())
        });
    }

    let mut cmd = Command::from(std_cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn '{}': {}", program, e))?;

    let pid = child.id().unwrap_or(0) as i32;
    if pid > 0 {
        procs.register(member_name, pid);
    }

    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();

    let stderr_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stderr).lines();
        let mut buf = String::new();
        while let Ok(Some(line)) = reader.next_line().await {
            if !buf.is_empty() {
                buf.push('\n');
            }
            buf.push_str(&line);
            if buf.len() > 8192 {
                break;
            }
        }
        buf
    });

    let mut reader = BufReader::new(stdout).lines();
    let mut cancelled = false;
    loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                cancelled = true;
                if pid > 0 {
                    kill_pgid(pid);
                }
                let _ = child.kill().await;
                break;
            }
            line = reader.next_line() => {
                match line {
                    Ok(Some(l)) => on_line(&l),
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
        }
    }

    let status = child.wait().await;
    procs.unregister(member_name);
    let stderr_text = stderr_task.await.unwrap_or_default();

    if cancelled {
        return Err("cancelled (member killed)".to_string());
    }

    let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
    Ok((code, stderr_text))
}

pub fn looks_like_quota_error(text: &str) -> bool {
    let l = text.to_ascii_lowercase();
    l.contains("rate limit")
        || l.contains("quota")
        || l.contains("overloaded")
        || l.contains("429")
        || l.contains("limit reached")
        || l.contains("exhausted")
        || l.contains("capacity")
}

pub fn make_activity(kind: &str, detail: &str) -> MemberActivity {
    MemberActivity {
        kind: kind.to_string(),
        detail: detail.chars().take(160).collect(),
        updated_at: Utc::now(),
    }
}

pub async fn discover_models(all: bool) -> ModelsResponse {
    let mut models = Vec::new();
    let mut pools = Vec::new();

    let claude_installed = which_exists("claude");
    pools.push(QuotaPoolStatus {
        pool: "claude-subscription".to_string(),
        backend: BackendKind::Claude,
        five_hour_remaining: if claude_installed {
            Some("live (reported per turn)".to_string())
        } else {
            None
        },
        five_hour_resets: None,
        weekly_remaining: None,
        weekly_resets: None,
        exhausted: !claude_installed,
    });

    let claude_models = [
        (
            "claude-opus-5-5",
            "Claude Opus 5.5 (Claude Subscription)",
            Some("high"),
            "UI, design, Claude Design Artifacts, core architecture, Gemini review",
        ),
        (
            "claude-opus-5-5",
            "Claude Opus 5.5 Medium (Claude Subscription)",
            Some("medium"),
            "Small UI polish / lighter Opus turns",
        ),
        (
            "claude-sonnet-5-5",
            "Claude Sonnet 5.5 (Claude Subscription)",
            Some("high"),
            "Non-visual frontend plumbing, fast backend/test loops",
        ),
        (
            "claude-sonnet-5-5",
            "Claude Sonnet 5.5 Medium (Claude Subscription)",
            Some("medium"),
            "Mechanical edits / fast iterations",
        ),
    ];
    for (id, display, effort, note) in claude_models {
        let model_key = match effort {
            Some("medium") => format!("{}-medium", id),
            _ => id.to_string(),
        };
        if !all && effort == Some("medium") {
            continue;
        }
        models.push(ModelInfo {
            id: model_key,
            display_name: display.to_string(),
            backend: BackendKind::Claude,
            family: ModelFamily::Claude,
            effort: effort.map(|s| s.to_string()),
            pool: "claude-subscription".to_string(),
            quota_remaining: Some("claude.ai subscription".to_string()),
            quota_resets: None,
            available: claude_installed,
            notes: Some(note.to_string()),
        });
    }

    let (agy_models, agy_pools) = agy::discover_agy_models_and_usage(all).await;
    models.extend(agy_models);
    pools.extend(agy_pools);

    let cursor_installed = which_exists("agent");
    if all || cursor_installed {
        models.push(ModelInfo {
            id: "cursor:grok".to_string(),
            display_name: "Grok via Cursor agent CLI".to_string(),
            backend: BackendKind::Cursor,
            family: ModelFamily::Grok,
            effort: None,
            pool: "cursor".to_string(),
            quota_remaining: None,
            quota_resets: None,
            available: cursor_installed,
            notes: Some("Optional 3rd family (requires `agent login` or CURSOR_API_KEY)".to_string()),
        });
    }

    if all {
        models.push(ModelInfo {
            id: "mock".to_string(),
            display_name: "Mock Clanker (offline testing)".to_string(),
            backend: BackendKind::Mock,
            family: ModelFamily::Other,
            effort: None,
            pool: "local-mock".to_string(),
            quota_remaining: Some("unlimited".to_string()),
            quota_resets: None,
            available: true,
            notes: Some("Zero-token deterministic clanker for testing & UI prototyping".to_string()),
        });
    }

    ModelsResponse { models, pools }
}

pub fn which_exists(bin: &str) -> bool {
    std::process::Command::new("which")
        .arg(bin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
