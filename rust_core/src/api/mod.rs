// api/mod.rs — Phase 4
// New: /chunks/embed, /chunks/similar, /diff/compute, /graph/export/dot, /graph/export/json

use axum::{
    Router, routing::{get, post},
    extract::{State, Json, Path},
    http::{StatusCode, header},
    response::IntoResponse,
};
use tower_http::cors::{CorsLayer, Any};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, error};

use crate::state::ProjectBrain;
use crate::scanner::Scanner;
use crate::chunker::Chunker;
use crate::graph::CallAnalyzer;
use crate::error_linker::ErrorLinker;
use crate::embedding::floats_to_bytes;
use crate::diff::{compute_diff, graph_to_dot};

type Brain = Arc<RwLock<ProjectBrain>>;

pub fn create_router(brain: Brain) -> Router {
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);
    Router::new()
        // Core
        .route("/health",                  get(health))
        .route("/scan",                    post(scan_project))
        .route("/stats",                   get(get_stats))
        .route("/memory/log",              post(log_memory))
        // Chunks
        .route("/chunks/file",             post(get_chunks_for_file))
        .route("/chunks/search",           post(search_chunks))
        .route("/chunks/embed",            post(store_embedding))      // Phase 4
        .route("/chunks/similar",          post(search_similar))       // Phase 4
        // Sessions
        .route("/session/create",          post(create_session))
        .route("/session/update",          post(update_session))
        .route("/session/resume",          post(resume_session))
        // Graph
        .route("/graph/build",             post(build_graph))
        .route("/graph/all",               get(graph_all))
        .route("/graph/chunk/:chunk_id",   get(graph_for_chunk))
        .route("/graph/export/dot",        get(graph_export_dot))      // Phase 4
        .route("/graph/export/json",       get(graph_export_json))     // Phase 4
        // Errors
        .route("/error/submit",            post(submit_error))
        .route("/error/recent",            get(recent_errors))
        // Diff (Phase 4)
        .route("/diff/compute",            post(diff_compute))
        // Projects
        .route("/projects",                get(list_projects))
        .route("/projects/switch",         post(switch_project))
        .layer(cors)
        .with_state(brain)
}

// ── HEALTH ────────────────────────────────────────────────────────

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({"status":"ok","service":"MVP Rust Core","version":"0.4.0"}))
}

// ── SCAN ──────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ScanRequest { project_root: String }

#[derive(Serialize)]
struct ScanResponse { project_id: String, scanned: usize, skipped: usize, errors: usize, chunks_generated: usize }

async fn scan_project(State(brain): State<Brain>, Json(req): Json<ScanRequest>) -> Result<impl IntoResponse, AppError> {
    let root = std::path::PathBuf::from(&req.project_root);
    if !root.exists() { return Err(AppError::msg(format!("Path not found: {}", req.project_root))); }

    let project_id = {
        let mut b = brain.write().await;
        let pid = b.register_project(&req.project_root)?;
        b.set_active_project(&pid);
        b.project_root = Some(root.clone());
        pid
    };

    let scan_result = Scanner::new(brain.clone()).scan(&root, &project_id).await?;
    let chunks = Chunker::new(brain.clone()).chunk_files(&scan_result.scanned_files, &root, &project_id).await?;
    brain.write().await.touch_project_scan(&project_id)?;

    Ok(Json(ScanResponse { project_id, scanned: scan_result.scanned, skipped: scan_result.skipped, errors: scan_result.errors, chunks_generated: chunks }))
}

// ── CHUNKS ────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct FileRequest { file_path: String }

async fn get_chunks_for_file(State(brain): State<Brain>, Json(req): Json<FileRequest>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.get_chunks_for_file(&req.file_path)?))
}

#[derive(Deserialize)]
struct SearchRequest { query: String }

async fn search_chunks(State(brain): State<Brain>, Json(req): Json<SearchRequest>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.search_chunks_by_name(&req.query)?))
}

// ── PHASE 4: EMBEDDING ENDPOINTS ──────────────────────────────────

/// POST /chunks/embed
/// Body: { chunk_id, project_id, embedding: [f32...] }
/// Called by Python Brain after computing embeddings with sentence-transformers
#[derive(Deserialize)]
struct EmbedRequest {
    chunk_id:   String,
    project_id: String,
    embedding:  Vec<f32>,
}

async fn store_embedding(State(brain): State<Brain>, Json(req): Json<EmbedRequest>) -> Result<impl IntoResponse, AppError> {
    brain.read().await.store_chunk_embedding(&req.chunk_id, &req.project_id, req.embedding)?;
    Ok(Json(serde_json::json!({"status":"stored","chunk_id":req.chunk_id})))
}

/// POST /chunks/similar
/// Body: { embedding: [f32...], top_k: 10 }
/// Returns top-k chunks by cosine similarity
#[derive(Deserialize)]
struct SimilarRequest {
    embedding: Vec<f32>,
    #[serde(default = "default_top_k")]
    top_k: usize,
}
fn default_top_k() -> usize { 10 }

async fn search_similar(State(brain): State<Brain>, Json(req): Json<SimilarRequest>) -> Result<impl IntoResponse, AppError> {
    let results = brain.read().await.search_chunks_similar(&req.embedding, req.top_k)?;
    Ok(Json(results))
}

// ── PHASE 4: DIFF ENDPOINT ────────────────────────────────────────

#[derive(Deserialize)]
struct DiffRequest {
    file_path:   String,
    old_content: String,
    new_content: String,
}

/// POST /diff/compute
/// Returns structured diff — used by Python Brain for diff-aware Guardian
async fn diff_compute(_: State<Brain>, Json(req): Json<DiffRequest>) -> impl IntoResponse {
    let diff = compute_diff(&req.file_path, &req.old_content, &req.new_content);
    Json(diff)
}

// ── SESSIONS ─────────────────────────────────────────────────────

#[derive(Deserialize)]
struct CreateSessionRequest { task_description: String, agent_type: String, context_snapshot: String }

async fn create_session(State(brain): State<Brain>, Json(req): Json<CreateSessionRequest>) -> Result<impl IntoResponse, AppError> {
    let sid = brain.write().await.create_session(&req.task_description, &req.agent_type, &req.context_snapshot)?;
    Ok(Json(serde_json::json!({"session_id":sid})))
}

#[derive(Deserialize)]
struct UpdateSessionRequest { session_id: String, progress_notes: String, log_entry: String }

async fn update_session(State(brain): State<Brain>, Json(req): Json<UpdateSessionRequest>) -> Result<impl IntoResponse, AppError> {
    brain.write().await.update_session_progress(&req.session_id, &req.progress_notes, &req.log_entry)?;
    Ok(Json(serde_json::json!({"status":"updated"})))
}

#[derive(Deserialize)]
struct ResumeRequest { agent_type: String }

async fn resume_session(State(brain): State<Brain>, Json(req): Json<ResumeRequest>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.get_latest_paused_session(&req.agent_type)?))
}

// ── STATS / MEMORY ────────────────────────────────────────────────

async fn get_stats(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.get_stats()?))
}

#[derive(Deserialize)]
struct MemoryLogRequest { entry_type: String, content: String, tags: Vec<String> }

async fn log_memory(State(brain): State<Brain>, Json(req): Json<MemoryLogRequest>) -> Result<impl IntoResponse, AppError> {
    let refs: Vec<&str> = req.tags.iter().map(|s| s.as_str()).collect();
    brain.write().await.log_memory(&req.entry_type, &req.content, &refs)?;
    Ok(Json(serde_json::json!({"status":"logged"})))
}

// ── GRAPH ─────────────────────────────────────────────────────────

async fn build_graph(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    let all_chunks = brain.read().await.get_all_chunks()?;
    if all_chunks.is_empty() {
        return Ok(Json(serde_json::json!({"status":"no chunks","nodes":0,"edges":0})));
    }
    let input: Vec<(String,String,String,String)> = all_chunks.iter()
        .map(|c| (c.id.clone(),c.name.clone(),c.content.clone(),c.file_path.clone())).collect();
    let name_to_id: std::collections::HashMap<&str,&str> = input.iter()
        .map(|(id,n,_,_)| (n.as_str(),id.as_str())).collect();
    let detected = CallAnalyzer::detect_edges(&input);
    let mut brain_w = brain.write().await;
    let mut count = 0;
    for e in &detected {
        let fid = match name_to_id.get(e.from_chunk_name.as_str()) { Some(i) => *i, None => continue };
        let tid = match name_to_id.get(e.to_chunk_name.as_str())   { Some(i) => *i, None => continue };
        brain_w.upsert_graph_edge(fid,&e.from_chunk_name,tid,&e.to_chunk_name,&e.edge_type.to_string(),&e.file_path)?;
        count += 1;
    }
    Ok(Json(serde_json::json!({"status":"built","nodes":all_chunks.len(),"new_edges_detected":count})))
}

async fn graph_all(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    let b = brain.read().await;
    let edges = b.get_all_graph_edges()?;
    let chunks = b.get_all_chunks()?;
    let nodes: Vec<serde_json::Value> = chunks.iter().map(|c| serde_json::json!({
        "chunk_id": c.id, "name": c.name, "file_path": c.file_path,
        "chunk_type": format!("{:?}",c.chunk_type), "language": format!("{:?}",c.language),
    })).collect();
    Ok(Json(serde_json::json!({"nodes":nodes,"edges":edges,"node_count":nodes.len(),"edge_count":edges.len()})))
}

async fn graph_for_chunk(State(brain): State<Brain>, Path(chunk_id): Path<String>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(serde_json::json!({"chunk_id":chunk_id,"edges":brain.read().await.get_edges_for_chunk(&chunk_id)?})))
}

// ── PHASE 4: GRAPH EXPORT ─────────────────────────────────────────

/// GET /graph/export/dot — Graphviz DOT format
async fn graph_export_dot(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    let b = brain.read().await;
    let edges = b.get_all_graph_edges()?;
    let chunks = b.get_all_chunks()?;
    let nodes: Vec<serde_json::Value> = chunks.iter().map(|c| serde_json::json!({
        "chunk_id": c.id, "chunk_name": c.name, "file_path": c.file_path,
    })).collect();
    let dot = graph_to_dot(&nodes, &edges);
    Ok((
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8"),
         (header::CONTENT_DISPOSITION, "attachment; filename=\"mvp_graph.dot\"")],
        dot,
    ))
}

/// GET /graph/export/json — raw JSON with full node+edge data
async fn graph_export_json(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    let b = brain.read().await;
    let edges = b.get_all_graph_edges()?;
    let chunks = b.get_all_chunks()?;
    let nodes: Vec<serde_json::Value> = chunks.iter().map(|c| serde_json::json!({
        "id": c.id, "name": c.name, "file_path": c.file_path,
        "type": format!("{:?}",c.chunk_type), "lang": format!("{:?}",c.language),
        "lines": [c.start_line, c.end_line],
    })).collect();
    Ok((
        [(header::CONTENT_DISPOSITION, "attachment; filename=\"mvp_graph.json\"")],
        Json(serde_json::json!({"nodes":nodes,"edges":edges})),
    ))
}

// ── ERRORS ───────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ErrorSubmitRequest { raw_error: String }

async fn submit_error(State(brain): State<Brain>, Json(req): Json<ErrorSubmitRequest>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(ErrorLinker::new(brain).link_error(&req.raw_error).await?))
}

async fn recent_errors(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.get_recent_errors(20)?))
}

// ── PROJECTS ─────────────────────────────────────────────────────

async fn list_projects(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.list_projects()?))
}

#[derive(Deserialize)]
struct SwitchProjectRequest { project_id: String }

async fn switch_project(State(brain): State<Brain>, Json(req): Json<SwitchProjectRequest>) -> Result<impl IntoResponse, AppError> {
    brain.write().await.set_active_project(&req.project_id);
    Ok(Json(serde_json::json!({"status":"switched","active_project_id":req.project_id})))
}

// ── ERROR HANDLING ────────────────────────────────────────────────

struct AppError(anyhow::Error);
impl AppError { fn msg(s: impl Into<String>) -> Self { AppError(anyhow::anyhow!(s.into())) } }
impl From<anyhow::Error> for AppError { fn from(e: anyhow::Error) -> Self { AppError(e) } }
impl IntoResponse for AppError {
    fn into_response(self) -> axum::response::Response {
        error!("API error: {}", self.0);
        (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error":self.0.to_string()}))).into_response()
    }
}
