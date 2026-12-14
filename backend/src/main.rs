mod acp_manager;
mod agent_registry;
mod approval_gate;
mod change_guide;
mod db;
#[cfg(test)]
mod e2e_tests;
mod external_integrations;
mod git_diff;
mod integrations;
mod llm;
mod models;
mod routes;
mod skills;
mod swarm;
mod team;
mod ws;

use crate::acp_manager::SessionTokenStore;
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

fn is_agent_session_allowed_route(method: &Method, path: &str) -> bool {
    if path == "/api/health" {
        return true;
    }
    if path.starts_with("/api/integrations/linear")
        || path.starts_with("/api/integrations/slack")
        || path.starts_with("/api/integrations/browser")
        || path == "/api/swarms"
        || path.starts_with("/api/swarms/")
    {
        return true;
    }
    if *method == Method::GET && path.starts_with("/api/attachments/") {
        return true;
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
            if !path.starts_with("/api/") || is_agent_session_allowed_route(&method, &path) {
                req.extensions_mut().insert(AuthContext::AgentSession(info));
                return next.run(req).await;
            }
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "Forbidden: agent session tokens may only access integration endpoints"
                })),
            )
                .into_response();
        }
    }

    if path == "/api/health" || !path.starts_with("/api/") {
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
    let swarms_shutdown = state.swarms.clone();
    let app = build_app(state, auth_token);

    let addr = SocketAddr::from((bind_ip, port));
    println!("clankers-backend listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            swarms_shutdown.shutdown_all();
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

    #[test]
    fn test_agent_session_allowed_routes() {
        assert!(is_agent_session_allowed_route(&Method::GET, "/api/health"));
        assert!(is_agent_session_allowed_route(
            &Method::GET,
            "/api/integrations/linear/issues"
        ));
        assert!(is_agent_session_allowed_route(
            &Method::POST,
            "/api/integrations/slack/messages"
        ));
        assert!(is_agent_session_allowed_route(
            &Method::POST,
            "/api/integrations/browser/capture"
        ));
        assert!(is_agent_session_allowed_route(
            &Method::GET,
            "/api/attachments/shot-1.png"
        ));
        assert!(!is_agent_session_allowed_route(
            &Method::DELETE,
            "/api/attachments/shot-1.png"
        ));
        assert!(!is_agent_session_allowed_route(&Method::GET, "/api/chats"));
        assert!(!is_agent_session_allowed_route(&Method::GET, "/api/settings"));
        assert!(!is_agent_session_allowed_route(
            &Method::POST,
            "/api/approvals/123/respond"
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
}
