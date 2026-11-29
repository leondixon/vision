mod computer;
mod db;
mod integrations;
mod llm;
mod macos;
mod models;
mod orchestrator;
mod routes;
mod scheduler;

use crate::db::Database;
use crate::routes::{build_router, AppState};
use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use tower_http::cors::{Any, CorsLayer};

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

    let db = Database::open(&data_dir).expect("Failed to initialize SQLite database");
    scheduler::spawn_scheduler(db.clone());

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = build_router(AppState { db }).layer(cors);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    println!("clankers-backend listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app).await.expect("Server error");
}
