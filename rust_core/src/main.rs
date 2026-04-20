mod scanner;
mod chunker;
mod graph;
mod state;
mod api;
mod watcher;
mod error_linker;
mod embedding;   // Phase 4: cosine similarity search
mod diff;        // Phase 4: diff-aware guardian + graph export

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

    info!("🧠 MVP Core Engine v0.4.0 starting...");

    let brain = Arc::new(RwLock::new(
        ProjectBrain::new("mvp_state.db").await?
    ));
    info!("✅ Project Brain initialized");

    let brain_watcher = brain.clone();
    tokio::spawn(async move {
        if let Err(e) = watcher::start_watcher(brain_watcher).await {
            tracing::error!("File watcher error: {}", e);
        }
    });
    info!("👁️  File watcher started");

    let app = create_router(brain.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080").await?;

    info!("🚀 Rust Core API v0.4.0 on http://127.0.0.1:8080");
    info!("   Phase 4 endpoints:");
    info!("   POST /chunks/embed       — store embedding for a chunk");
    info!("   POST /chunks/similar     — cosine similarity search");
    info!("   POST /diff/compute       — compute unified diff");
    info!("   GET  /graph/export/dot   — export graph as DOT");
    info!("   GET  /graph/export/json  — export graph as JSON");

    axum::serve(listener, app).await?;
    Ok(())
}
