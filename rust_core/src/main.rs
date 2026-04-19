mod scanner;
mod chunker;
mod graph;
mod state;
mod api;
mod watcher;
mod error_linker;  // Phase 2

use anyhow::Result;
use tracing::info;
use tracing_subscriber::EnvFilter;
use std::sync::Arc;
use tokio::sync::RwLock;

use state::ProjectBrain;
use api::create_router;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::from_default_env()
                .add_directive("mvp_core=debug".parse()?)
        )
        .init();

    info!("🧠 MVP Core Engine v0.2.0 starting...");

    // Initialize the shared Project Brain (persistent SQLite)
    let brain = Arc::new(RwLock::new(
        ProjectBrain::new("mvp_state.db").await?
    ));
    info!("✅ Project Brain initialized");

    // Start file watcher in background
    let brain_watcher = brain.clone();
    tokio::spawn(async move {
        if let Err(e) = watcher::start_watcher(brain_watcher).await {
            tracing::error!("File watcher error: {}", e);
        }
    });
    info!("👁️  File watcher started");

    // Start Axum API
    let app = create_router(brain.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080").await?;

    info!("🚀 Rust Core API on http://127.0.0.1:8080");
    info!("📡 Endpoints:");
    info!("   POST /scan             — scan a project");
    info!("   POST /chunks/search    — search chunks by name");
    info!("   POST /graph/build      — build call graph");
    info!("   GET  /graph/all        — full graph JSON");
    info!("   GET  /graph/chunk/:id  — edges for a chunk");
    info!("   POST /error/submit     — link runtime error to chunk");
    info!("   GET  /error/recent     — last 20 linked errors");
    info!("   GET  /stats            — brain stats");

    axum::serve(listener, app).await?;
    Ok(())
}
