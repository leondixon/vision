mod acp_manager;
mod agent_registry;
mod agent_updates;
mod approval_gate;
mod change_guide;
mod chat_title;
mod db;
#[cfg(test)]
mod e2e_tests;
mod external_integrations;
mod git_diff;
mod grok_bot;
mod integrations;
mod llm;
mod markdown_files;
mod mcp_registry;
mod mcp_sign_in;
mod models;
mod routes;
mod setup;
mod skills;
mod swarm;
mod team;
mod terminal;
mod work;
mod ws;

use crate::acp_manager::{SessionTokenInfo, SessionTokenStore};
use crate::agent_registry::AgentRegistry;
use crate::db::Database;
use crate::routes::{build_router, AppState, AuthContext};
use axum::{
    extract::Request,
    http::{header, HeaderName, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Json, Router,
};
use serde_json::json;
use std::env;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_bearer(auth_header: Option<&str>) -> Option<&str> {
    let h = auth_header?;
    h.strip_prefix("Bearer ")
        .or_else(|| h.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn check_auth_token(
    expected: &str,
    auth_header: Option<&str>,
    query: Option<&str>,
) -> bool {
    if expected.is_empty() {
        return true;
    }
    let expected_bytes = expected.as_bytes();
    if let Some(bearer) = extract_bearer(auth_header) {
        if constant_time_eq(bearer.as_bytes(), expected_bytes) {
            return true;
        }
    }
    if let Some(q) = query {
        for pair in q.split('&') {
            if let Some(val) = pair.strip_prefix("token=") {
                if constant_time_eq(val.as_bytes(), expected_bytes) {
                    return true;
                }
            }
        }
    }
    false
}

fn is_single_path_segment(s: &str) -> bool {
    !s.is_empty() && !s.contains('/')
}

fn is_grok_bot_callback_route(method: &Method, path: &str) -> bool {
    if *method != Method::POST {
        return false;
    }
    let Some(seg) = path.strip_prefix("/api/integrations/grok-bot/callback/") else {
        return false;
    };
    let lower = seg.to_ascii_lowercase();
    is_single_path_segment(seg)
        && seg != "."
        && seg != ".."
        && !seg.contains('\\')
        && !lower.contains("%2f")
        && !lower.contains("%5c")
}

fn is_agent_session_allowed_route(info: &SessionTokenInfo, method: &Method, path: &str) -> bool {
    // Automation scope: strictly limited to health, team state, and triggering/posting for own pid.
    if info.agent_id == "team-automation" {
        let Some(pid) = info
            .chat_id
            .strip_prefix("team-automation:")
            .filter(|s| is_single_path_segment(s))
        else {
            return false;
        };
        if *method == Method::GET && (path == "/api/health" || path == "/api/team/state") {
            return true;
        }
        if *method == Method::POST {
            if let Some(rest) = path.strip_prefix("/api/team/personas/") {
                if let Some(path_pid) = rest
                    .strip_suffix("/trigger")
                    .or_else(|| rest.strip_suffix("/post"))
                {
                    return path_pid == pid;
                }
            }
        }
        return false;
    }

    // Agent scope (coding chats, swarm workers, persona turns).
    if *method == Method::GET && path == "/api/health" {
        return true;
    }
    if path == "/api/integrations/linear"
        || path.starts_with("/api/integrations/linear/")
        || path == "/api/integrations/slack"
        || path.starts_with("/api/integrations/slack/")
        || path == "/api/integrations/browser"
        || (path.starts_with("/api/integrations/browser/")
            && path != "/api/integrations/browser/install")
        || path == "/api/swarms"
        || path.starts_with("/api/swarms/")
    {
        return true;
    }
    if *method == Method::GET {
        if path.starts_with("/api/attachments/") {
            return true;
        }
        if matches!(
            path,
            "/api/agents"
                | "/api/integrations/models"
                | "/api/skills"
                | "/api/projects"
                | "/api/chats"
                | "/api/streams"
                | "/api/search"
                | "/api/team/state"
                | "/api/ui/state"
                | "/api/integrations/grok-bot/bots"
                | "/api/integrations/grok-bot/requests"
        ) {
            return true;
        }
        if let Some(rest) = path.strip_prefix("/api/integrations/grok-bot/requests/") {
            return is_single_path_segment(rest);
        }
        if let Some(rest) = path.strip_prefix("/api/projects/") {
            if is_single_path_segment(rest) {
                return true;
            }
            if let Some(id) = rest.strip_suffix("/git/branches") {
                return is_single_path_segment(id);
            }
        }
        if let Some(rest) = path.strip_prefix("/api/chats/") {
            if is_single_path_segment(rest) {
                return true;
            }
            if let Some(id) = rest
                .strip_suffix("/messages")
                .or_else(|| rest.strip_suffix("/diff"))
            {
                return is_single_path_segment(id);
            }
        }
        if let Some(rest) = path.strip_prefix("/api/team/personas/") {
            if let Some(id) = rest.strip_suffix("/triggers") {
                return is_single_path_segment(id);
            }
        }
        return false;
    }

    if *method == Method::POST {
        if path == "/api/chats" || path == "/api/team/run" {
            return true;
        }
        if path == "/api/ui/command" {
            return info
                .chat_id
                .strip_prefix("team:")
                .is_some_and(is_single_path_segment);
        }
        if let Some(rest) = path.strip_prefix("/api/chats/") {
            if let Some(id) = rest
                .strip_suffix("/messages")
                .or_else(|| rest.strip_suffix("/stop"))
            {
                return is_single_path_segment(id);
            }
        }
        if let Some(rest) = path.strip_prefix("/api/team/personas/") {
            if let Some(id) = rest
                .strip_suffix("/trigger")
                .or_else(|| rest.strip_suffix("/post"))
                .or_else(|| rest.strip_suffix("/run"))
                .or_else(|| rest.strip_suffix("/stop"))
            {
                return is_single_path_segment(id);
            }
        }
        if let Some(rest) = path.strip_prefix("/api/team/cards/") {
            if let Some(id) = rest.strip_suffix("/status") {
                return is_single_path_segment(id);
            }
        }
        if let Some(rest) = path.strip_prefix("/api/integrations/grok-bot/bots/") {
            if let Some(id) = rest.strip_suffix("/ask") {
                return is_single_path_segment(id);
            }
        }
    }

    if *method == Method::PATCH {
        if let Some(id) = path.strip_prefix("/api/chats/") {
            return is_single_path_segment(id);
        }
    }

    false
}

#[derive(Clone)]
struct AuthMiddlewareState {
    expected_token: Arc<String>,
    session_tokens: SessionTokenStore,
}

async fn auth_middleware(
    axum::extract::State(auth_state): axum::extract::State<AuthMiddlewareState>,
    mut req: Request,
    next: Next,
) -> Response {
    if req.method() == Method::OPTIONS {
        req.extensions_mut().insert(AuthContext::UiClient);
        return next.run(req).await;
    }

    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let auth_header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    // ALWAYS check scoped agent session tokens FIRST — even when CLANKERS_AUTH_TOKEN is empty —
    // so CLI invocations from ACP agents are strictly identified as AgentSession and least-privileged.
    if let Some(bearer) = extract_bearer(auth_header.as_deref()) {
        if let Some(info) = auth_state.session_tokens.lookup(bearer) {
            if !path.starts_with("/api/") || is_agent_session_allowed_route(&info, &method, &path) {
                req.extensions_mut().insert(AuthContext::AgentSession(info));
                return next.run(req).await;
            }
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": format!("Forbidden: agent session tokens cannot access {method} {path}")
                })),
            )
                .into_response();
        }
    }

    if path == "/api/health"
        || !path.starts_with("/api/")
        || is_grok_bot_callback_route(&method, &path)
    {
        req.extensions_mut().insert(AuthContext::UiClient);
        return next.run(req).await;
    }

    if auth_state.expected_token.is_empty() {
        req.extensions_mut().insert(AuthContext::UiClient);
        return next.run(req).await;
    }

    let query = req.uri().query();
    if check_auth_token(&auth_state.expected_token, auth_header.as_deref(), query) {
        req.extensions_mut().insert(AuthContext::UiClient);
        next.run(req).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Unauthorized" })),
        )
            .into_response()
    }
}

pub(crate) fn validate_bind_auth(bind_ip: IpAddr, auth_token: &str) -> Result<(), String> {
    if !bind_ip.is_loopback() && auth_token.trim().is_empty() {
        return Err(format!(
            "Refusing to bind to non-loopback address {bind_ip} without CLANKERS_AUTH_TOKEN set. \
             Set CLANKERS_AUTH_TOKEN to a strong bearer secret before exposing the backend on a network interface."
        ));
    }
    Ok(())
}

pub(crate) fn is_cors_origin_allowed(
    origin: &str,
    port: u16,
    allow_remote: bool,
    extra_origins: &[String],
) -> bool {
    if allow_remote {
        return true;
    }
    let o = origin.trim();
    if o.is_empty() {
        return false;
    }
    let port_127 = format!("http://127.0.0.1:{port}");
    let port_localhost = format!("http://localhost:{port}");
    if o == "null"
        || o == "http://127.0.0.1:4000"
        || o == "http://localhost:4000"
        || o == port_127
        || o == port_localhost
        || o.starts_with("file://")
        || o.starts_with("app://")
    {
        return true;
    }
    extra_origins
        .iter()
        .any(|allowed| allowed == "*" || allowed.eq_ignore_ascii_case(o))
}

fn build_cors_layer(port: u16) -> CorsLayer {
    let allow_remote = env::var("CLANKERS_ALLOW_REMOTE_ORIGINS")
        .ok()
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);

    let extra_origins: Vec<String> = env::var("CLANKERS_CORS_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let wildcard = allow_remote || extra_origins.iter().any(|o| o == "*");

    let allow_origin = if wildcard {
        AllowOrigin::any()
    } else {
        AllowOrigin::predicate(move |origin: &HeaderValue, _| {
            origin
                .to_str()
                .map(|o| is_cors_origin_allowed(o, port, false, &extra_origins))
                .unwrap_or(false)
        })
    };

    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::ACCEPT,
            HeaderName::from_static("x-require-approval"),
        ])
}

pub(crate) fn build_app(state: AppState, auth_token: Arc<String>) -> Router {
    let port = state.port;
    let auth_state = AuthMiddlewareState {
        expected_token: auth_token,
        session_tokens: state.session_tokens.clone(),
    };
    build_router(state)
        .layer(middleware::from_fn_with_state(auth_state, auth_middleware))
        .layer(build_cors_layer(port))
}

async fn shutdown_signal() {
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => {
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate => {}
    }
}

#[tokio::main]
async fn main() {
    let port: u16 = env::var("CLANKERS_PORT")
        .or_else(|_| env::var("PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(47821);

    let data_dir = env::var("CLANKERS_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("Clankers")
        });

    let auth_token = Arc::new(
        env::var("CLANKERS_AUTH_TOKEN")
            .unwrap_or_default()
            .trim()
            .to_string(),
    );

    let bind_ip: IpAddr = env::var("CLANKERS_BIND")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|raw| {
            raw.parse::<IpAddr>().unwrap_or_else(|e| {
                panic!("Invalid CLANKERS_BIND '{raw}': {e}");
            })
        })
        .unwrap_or_else(|| IpAddr::from([127, 0, 0, 1]));

    if let Err(msg) = validate_bind_auth(bind_ip, &auth_token) {
        eprintln!("ERROR: {msg}");
        std::process::exit(1);
    }

    let db = Database::open(&data_dir).expect("Failed to initialize SQLite database");
    let agents = AgentRegistry::open(&data_dir).expect("Failed to initialize AgentRegistry");
    integrations::spawn_acp_prewarm(db.get_settings().unwrap_or_default());

    let state = AppState::new_with_data_dir(db, agents, data_dir, port);
    let _team_scheduler = crate::team::runner::spawn_scheduler(state.clone());
    let resume_state = state.clone();
    let swarms_shutdown = state.swarms.clone();
    let grok_bot_shutdown = state.grok_bot.clone();
    let app = build_app(state, auth_token);

    let addr = SocketAddr::from((bind_ip, port));
    println!("clankers-backend listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");
    tokio::spawn(async move {
        routes::resume_after_dev_reload(resume_state).await;
    });
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            swarms_shutdown.shutdown_all();
            grok_bot_shutdown.shutdown_sync();
        })
        .await
        .expect("Server error");
}

#[cfg(test)]
mod auth_tests {
    use super::*;

    #[test]
    fn test_check_auth_token() {
        assert!(check_auth_token("", None, None));
        assert!(!check_auth_token("secret123", None, None));
        assert!(!check_auth_token("secret123", Some("Bearer wrong"), None));
        assert!(check_auth_token("secret123", Some("Bearer secret123"), None));
        assert!(check_auth_token("secret123", Some("bearer secret123"), None));
        assert!(check_auth_token(
            "secret123",
            None,
            Some("foo=1&token=secret123&bar=2")
        ));
        assert!(!check_auth_token("secret123", None, Some("token=wrong")));
    }

    fn sample_token(chat_id: &str, agent_id: &str) -> SessionTokenInfo {
        SessionTokenInfo {
            token: "clks_test".into(),
            chat_id: chat_id.into(),
            agent_id: agent_id.into(),
            workspace_dir: "/tmp".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn test_agent_session_allowed_routes() {
        let agent = sample_token("chat-123", "claude");

        // Allowed agent-scope GET routes
        for path in [
            "/api/health",
            "/api/integrations/linear/issues",
            "/api/integrations/models",
            "/api/attachments/shot-1.png",
            "/api/agents",
            "/api/skills",
            "/api/projects",
            "/api/projects/proj-1",
            "/api/projects/proj-1/git/branches",
            "/api/chats",
            "/api/chats/c1",
            "/api/chats/c1/messages",
            "/api/chats/c1/diff",
            "/api/streams",
            "/api/search",
            "/api/team/state",
            "/api/team/personas/pm/triggers",
            "/api/ui/state",
            "/api/swarms",
            "/api/swarms/sw-1/board",
        ] {
            assert!(
                is_agent_session_allowed_route(&agent, &Method::GET, path),
                "expected agent GET {path} allowed"
            );
        }

        // Allowed agent-scope POST routes (coding chat session)
        for path in [
            "/api/integrations/slack/messages",
            "/api/integrations/browser/capture",
            "/api/chats",
            "/api/chats/c1/messages",
            "/api/chats/c1/stop",
            "/api/team/personas/pm/trigger",
            "/api/team/personas/pm/post",
            "/api/team/personas/pm/run",
            "/api/team/personas/pm/stop",
            "/api/team/run",
            "/api/team/cards/card-1/status",
            "/api/swarms/sw-1/board",
        ] {
            assert!(
                is_agent_session_allowed_route(&agent, &Method::POST, path),
                "expected agent POST {path} allowed"
            );
        }

        // POST /api/ui/command is ONLY allowed for personal bot (team:<pid>) sessions
        let team_persona = sample_token("team:pm", "claude");
        assert!(
            is_agent_session_allowed_route(&team_persona, &Method::POST, "/api/ui/command"),
            "expected team:<pid> persona session POST /api/ui/command allowed"
        );
        let bad_team = sample_token("team:", "claude");
        assert!(
            !is_agent_session_allowed_route(&bad_team, &Method::POST, "/api/ui/command"),
            "expected malformed team: session POST /api/ui/command DENIED"
        );
        let swarm_worker = sample_token("swarm:sw1:worker", "claude");
        assert!(
            !is_agent_session_allowed_route(&swarm_worker, &Method::POST, "/api/ui/command"),
            "expected swarm worker POST /api/ui/command DENIED"
        );

        // Allowed agent-scope PATCH routes (ownership enforced in route handler)
        assert!(
            is_agent_session_allowed_route(&agent, &Method::PATCH, "/api/chats/c1"),
            "expected agent PATCH /api/chats/c1 allowed for ownership-checked updates"
        );

        // Denied agent-scope routes
        for (method, path) in [
            (Method::GET, "/api/settings"),
            (Method::PATCH, "/api/settings"),
            (Method::GET, "/api/ws"),
            (Method::POST, "/api/ui/state"),
            (Method::POST, "/api/ui/command"),
            (Method::GET, "/api/permissions"),
            (Method::POST, "/api/permissions/p1/respond"),
            (Method::GET, "/api/approvals"),
            (Method::POST, "/api/approvals/123/respond"),
            (Method::POST, "/api/integrations/browser/install"),
            (Method::POST, "/api/agents"),
            (Method::PATCH, "/api/agents/agy"),
            (Method::DELETE, "/api/agents/agy"),
            (Method::POST, "/api/projects"),
            (Method::PATCH, "/api/projects/p1"),
            (Method::DELETE, "/api/projects/p1"),
            (Method::PATCH, "/api/chats/c1/extra"),
            (Method::DELETE, "/api/chats/c1"),
            (Method::DELETE, "/api/chats/c1/messages"),
            (Method::POST, "/api/chats/c1/messages/stream"),
            (Method::POST, "/api/chats/c1/messages/regenerate/stream"),
            (Method::POST, "/api/chats/c1/handoff"),
            (Method::POST, "/api/chats/c1/handoff/preview"),
            (Method::GET, "/api/chats/c1/guide"),
            (Method::POST, "/api/chats/c1/guide/generate"),
            (Method::PUT, "/api/chats/c1/guide/reviewed"),
            (Method::GET, "/api/chats/c1/markdown-files"),
            (Method::GET, "/api/chats/c1/markdown-files/read"),
            (Method::GET, "/api/chats/c1/doc-comments"),
            (Method::POST, "/api/chats/c1/doc-comments"),
            (Method::POST, "/api/chats/c1/doc-comments/mark-sent"),
            (Method::PATCH, "/api/doc-comments/dcmt-1"),
            (Method::DELETE, "/api/doc-comments/dcmt-1"),
            (Method::POST, "/api/chats/c1/context/reset"),
            (Method::PATCH, "/api/messages/m1"),
            (Method::DELETE, "/api/messages/m1"),
            (Method::POST, "/api/team/personas"),
            (Method::PATCH, "/api/team/personas/pm"),
            (Method::DELETE, "/api/team/personas/pm"),
            (Method::POST, "/api/team/messages"),
            (Method::POST, "/api/team/chat-outcomes"),
            (Method::POST, "/api/team/reset"),
            (Method::POST, "/api/attachments"),
            (Method::POST, "/api/attachments/raw"),
            (Method::DELETE, "/api/attachments/shot-1.png"),
        ] {
            assert!(
                !is_agent_session_allowed_route(&agent, &method, path),
                "expected agent {method} {path} DENIED"
            );
        }
    }

    #[test]
    fn test_automation_session_strict_pid_scope() {
        let auto = sample_token("team-automation:pm", "team-automation");

        assert!(is_agent_session_allowed_route(
            &auto,
            &Method::GET,
            "/api/health"
        ));
        assert!(is_agent_session_allowed_route(
            &auto,
            &Method::GET,
            "/api/team/state"
        ));
        assert!(is_agent_session_allowed_route(
            &auto,
            &Method::POST,
            "/api/team/personas/pm/trigger"
        ));
        assert!(is_agent_session_allowed_route(
            &auto,
            &Method::POST,
            "/api/team/personas/pm/post"
        ));

        // Cross-persona and all other routes MUST be denied
        for (method, path) in [
            (Method::POST, "/api/team/personas/eng/trigger"),
            (Method::POST, "/api/team/personas/eng/post"),
            (Method::POST, "/api/team/personas/pm/run"),
            (Method::POST, "/api/team/personas/pm/stop"),
            (Method::GET, "/api/team/personas/pm/triggers"),
            (Method::POST, "/api/team/run"),
            (Method::GET, "/api/chats"),
            (Method::POST, "/api/chats"),
            (Method::PATCH, "/api/chats/c1"),
            (Method::GET, "/api/ui/state"),
            (Method::POST, "/api/ui/state"),
            (Method::POST, "/api/ui/command"),
            (Method::GET, "/api/integrations/linear/issues"),
            (Method::POST, "/api/integrations/slack/messages"),
            (Method::GET, "/api/swarms"),
            (Method::GET, "/api/settings"),
        ] {
            assert!(
                !is_agent_session_allowed_route(&auto, &method, path),
                "expected automation {method} {path} DENIED"
            );
        }

        // Malformed automation chat_id denies everything
        let bad_auto = sample_token("team-automation:", "team-automation");
        assert!(!is_agent_session_allowed_route(
            &bad_auto,
            &Method::GET,
            "/api/health"
        ));
        let bad_auto2 = sample_token("team:pm", "team-automation");
        assert!(!is_agent_session_allowed_route(
            &bad_auto2,
            &Method::GET,
            "/api/team/state"
        ));
    }

    #[test]
    fn test_validate_bind_auth() {
        assert!(validate_bind_auth(IpAddr::from([127, 0, 0, 1]), "").is_ok());
        assert!(validate_bind_auth("::1".parse().unwrap(), "").is_ok());
        assert!(validate_bind_auth(IpAddr::from([0, 0, 0, 0]), "").is_err());
        assert!(validate_bind_auth(IpAddr::from([100, 64, 0, 10]), "   ").is_err());
        assert!(validate_bind_auth(IpAddr::from([0, 0, 0, 0]), "secret-token").is_ok());
        assert!(validate_bind_auth(IpAddr::from([100, 64, 0, 10]), "secret-token").is_ok());
    }

    #[test]
    fn test_cors_origin_matching() {
        assert!(is_cors_origin_allowed("http://localhost:4000", 47821, false, &[]));
        assert!(is_cors_origin_allowed("http://127.0.0.1:4000", 47821, false, &[]));
        assert!(is_cors_origin_allowed("http://127.0.0.1:47821", 47821, false, &[]));
        assert!(is_cors_origin_allowed("file://", 47821, false, &[]));
        assert!(is_cors_origin_allowed("app://clankers", 47821, false, &[]));
        assert!(is_cors_origin_allowed("null", 47821, false, &[]));
        assert!(!is_cors_origin_allowed("http://localhost:5173", 47821, false, &[]));
        assert!(!is_cors_origin_allowed("https://evil.example", 47821, false, &[]));
        assert!(is_cors_origin_allowed(
            "https://my-vm.tailnet.ts.net",
            47821,
            true,
            &[]
        ));
        assert!(is_cors_origin_allowed(
            "http://100.64.0.12:4000",
            47821,
            false,
            &["http://100.64.0.12:4000".to_string()]
        ));
        assert!(is_cors_origin_allowed(
            "https://anything.example",
            47821,
            false,
            &["*".to_string()]
        ));
    }

    #[test]
    fn test_grok_bot_agent_session_allowlist() {
        let agent = sample_token("chat-123", "claude");

        for (method, path) in [
            (Method::GET, "/api/integrations/grok-bot/bots"),
            (Method::POST, "/api/integrations/grok-bot/bots/pm/ask"),
            (
                Method::POST,
                "/api/integrations/grok-bot/bots/gb_12345678/ask",
            ),
            (Method::GET, "/api/integrations/grok-bot/requests"),
            (Method::GET, "/api/integrations/grok-bot/requests/gbr_123"),
        ] {
            assert!(
                is_agent_session_allowed_route(&agent, &method, path),
                "expected agent {method} {path} ALLOWED"
            );
        }

        for (method, path) in [
            (Method::POST, "/api/integrations/grok-bot/bots"),
            (Method::PATCH, "/api/integrations/grok-bot/bots/gb_1"),
            (Method::DELETE, "/api/integrations/grok-bot/bots/gb_1"),
            (Method::GET, "/api/integrations/grok-bot/config"),
            (Method::PATCH, "/api/integrations/grok-bot/config"),
            (Method::POST, "/api/integrations/grok-bot/tunnel/start"),
            (Method::POST, "/api/integrations/grok-bot/tunnel/stop"),
            (Method::POST, "/api/integrations/grok-bot/callback/gbr_1"),
            (Method::GET, "/api/integrations/grok-bot/bots/pm/ask"),
            (Method::POST, "/api/integrations/grok-bot/bots/a/b/ask"),
            (Method::GET, "/api/integrations/grok-bot/requests/a/b"),
        ] {
            assert!(
                !is_agent_session_allowed_route(&agent, &method, path),
                "expected agent {method} {path} DENIED"
            );
        }

        // team-automation tokens must be denied ALL grok-bot routes
        let auto = sample_token("team-automation:pm", "team-automation");
        for (method, path) in [
            (Method::GET, "/api/integrations/grok-bot/bots"),
            (Method::POST, "/api/integrations/grok-bot/bots/pm/ask"),
            (Method::GET, "/api/integrations/grok-bot/requests"),
            (Method::GET, "/api/integrations/grok-bot/requests/gbr_1"),
            (Method::GET, "/api/integrations/grok-bot/config"),
            (Method::POST, "/api/integrations/grok-bot/callback/gbr_1"),
        ] {
            assert!(
                !is_agent_session_allowed_route(&auto, &method, path),
                "expected team-automation {method} {path} DENIED"
            );
        }
    }

    #[test]
    fn test_grok_bot_callback_route_exemption() {
        assert!(is_grok_bot_callback_route(
            &Method::POST,
            "/api/integrations/grok-bot/callback/gbr_abc123"
        ));
        for (method, path) in [
            (Method::GET, "/api/integrations/grok-bot/callback/gbr_abc"),
            (Method::PATCH, "/api/integrations/grok-bot/callback/gbr_abc"),
            (Method::DELETE, "/api/integrations/grok-bot/callback/gbr_abc"),
            (Method::POST, "/api/integrations/grok-bot/callback/"),
            (Method::POST, "/api/integrations/grok-bot/callback/a/b"),
            (Method::POST, "/api/integrations/grok-bot/callback/.."),
            (Method::POST, "/api/integrations/grok-bot/callback/."),
            (Method::POST, "/api/integrations/grok-bot/callback/a%2fb"),
            (Method::POST, "/api/integrations/grok-bot/callback/a%2Fb"),
            (Method::POST, "/api/integrations/grok-bot/callback/a%5cb"),
            (Method::POST, "/api/integrations/grok-bot/config"),
        ] {
            assert!(
                !is_grok_bot_callback_route(&method, path),
                "expected callback exemption FALSE for {method} {path}"
            );
        }
    }
}
