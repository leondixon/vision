mod artifacts;
mod bot_code;
mod computer;
mod db;
mod feedback;
mod guide_store;
mod integrations;
mod linear;
mod llm;
mod lsp;
mod macos;
mod models;
mod orchestrator;
mod pr_guide;
mod routes;
mod runs;
mod scheduler;
mod teach;
mod worktrees;

use crate::db::Database;
use crate::routes::{build_router, AppState};
use crate::runs::RunManager;
use axum::{
    extract::Request,
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::env;
use std::net::SocketAddr;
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

pub(crate) fn check_auth_token(
    expected: &str,
    auth_header: Option<&str>,
    query: Option<&str>,
) -> bool {
    if expected.is_empty() {
        return true;
    }
    let expected_bytes = expected.as_bytes();
    if let Some(h) = auth_header {
        if let Some(bearer) = h.strip_prefix("Bearer ").or_else(|| h.strip_prefix("bearer ")) {
            if constant_time_eq(bearer.trim().as_bytes(), expected_bytes) {
                return true;
            }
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

async fn auth_middleware(
    axum::extract::State(expected_token): axum::extract::State<Arc<String>>,
    req: Request,
    next: Next,
) -> Response {
    if expected_token.is_empty() {
        return next.run(req).await;
    }
    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }
    let path = req.uri().path();
    if path == "/api/health"
        || path == "/api/webhooks/linear"
        || path.starts_with("/api/webhooks/bot/")
        || !path.starts_with("/api/")
    {
        return next.run(req).await;
    }

    let auth_header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let query = req.uri().query();

    if check_auth_token(&expected_token, auth_header, query) {
        next.run(req).await
    } else {
        (StatusCode::UNAUTHORIZED, Json(json!({ "error": "Unauthorized" }))).into_response()
    }
}

fn build_cors_layer(port: u16) -> CorsLayer {
    let origins: Vec<HeaderValue> = vec![
        "http://127.0.0.1:5173".parse().unwrap(),
        "http://localhost:5173".parse().unwrap(),
        "null".parse().unwrap(),
        format!("http://127.0.0.1:{port}").parse().unwrap(),
    ];

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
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
        ])
}

async fn shutdown_signal(runs: RunManager) {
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
    println!("[runs] Shutting down cleanly; preserving active runs for restart...");
    runs.shutdown_for_restart().await;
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

    let db = Database::open(&data_dir).expect("Failed to initialize SQLite database");
    scheduler::spawn_scheduler(db.clone());
    let runs = RunManager::new(db.clone());
    routes::spawn_linear_awaiting_poller(db.clone(), runs.clone());
    integrations::spawn_acp_prewarm(db.get_settings().unwrap_or_default());
    let resumed = runs.resume_interrupted_runs().await;
    if resumed > 0 {
        println!("[runs] Resumed {resumed} interrupted agent run(s)");
    }

    let cors = build_cors_layer(port);

    let app = build_router(AppState {
        db,
        runs: runs.clone(),
    })
    .layer(middleware::from_fn_with_state(auth_token, auth_middleware))
    .layer(cors);

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    println!("clankers-backend listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(runs))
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
        assert!(check_auth_token("secret123", None, Some("foo=1&token=secret123&bar=2")));
        assert!(!check_auth_token("secret123", None, Some("token=wrong")));
    }
}
