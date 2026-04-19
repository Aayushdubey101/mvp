// api/mod.rs — Phase 3: multi-project endpoints added
use axum::{
    Router, routing::{get, post},
    extract::{State, Json, Path},
    http::StatusCode, response::IntoResponse,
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

type Brain = Arc<RwLock<ProjectBrain>>;

pub fn create_router(brain: Brain) -> Router {
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);
    Router::new()
        .route("/health",                get(health))
        .route("/scan",                  post(scan_project))
        .route("/chunks/file",           post(get_chunks_for_file))
        .route("/chunks/search",         post(search_chunks))
        .route("/session/create",        post(create_session))
        .route("/session/update",        post(update_session))
        .route("/session/resume",        post(resume_session))
        .route("/stats",                 get(get_stats))
        .route("/memory/log",            post(log_memory))
        .route("/graph/build",           post(build_graph))
        .route("/graph/all",             get(graph_all))
        .route("/graph/chunk/:chunk_id", get(graph_for_chunk))
        .route("/error/submit",          post(submit_error))
        .route("/error/recent",          get(recent_errors))
        // Phase 3: multi-project
        .route("/projects",              get(list_projects))
        .route("/projects/switch",       post(switch_project))
        .layer(cors)
        .with_state(brain)
}

// ── HEALTH ───────────────────────────────────────────────────────

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({"status":"ok","service":"MVP Rust Core","version":"0.3.0"}))
}

// ── SCAN ─────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ScanRequest { project_root: String }

#[derive(Serialize)]
struct ScanResponse { project_id: String, scanned: usize, skipped: usize, errors: usize, chunks_generated: usize }

async fn scan_project(
    State(brain): State<Brain>,
    Json(req): Json<ScanRequest>,
) -> Result<impl IntoResponse, AppError> {
    let root = std::path::PathBuf::from(&req.project_root);
    if !root.exists() {
        return Err(AppError::msg(format!("Path does not exist: {}", req.project_root)));
    }

    // Register or retrieve project
    let project_id = {
        let mut b = brain.write().await;
        let pid = b.register_project(&req.project_root)?;
        b.set_active_project(&pid);
        b.project_root = Some(root.clone());
        pid
    };

    info!("Scan: project_id={} path={}", project_id, req.project_root);

    let scanner = Scanner::new(brain.clone());
    let scan_result = scanner.scan(&root, &project_id).await?;

    let chunker = Chunker::new(brain.clone());
    let chunks = chunker.chunk_files(&scan_result.scanned_files, &root, &project_id).await?;

    { brain.write().await.touch_project_scan(&project_id)?; }

    Ok(Json(ScanResponse {
        project_id,
        scanned: scan_result.scanned,
        skipped: scan_result.skipped,
        errors: scan_result.errors,
        chunks_generated: chunks,
    }))
}

// ── CHUNKS ───────────────────────────────────────────────────────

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

// ── SESSIONS ─────────────────────────────────────────────────────

#[derive(Deserialize)]
struct CreateSessionRequest { task_description: String, agent_type: String, context_snapshot: String }

async fn create_session(State(brain): State<Brain>, Json(req): Json<CreateSessionRequest>) -> Result<impl IntoResponse, AppError> {
    let session_id = brain.write().await.create_session(&req.task_description, &req.agent_type, &req.context_snapshot)?;
    Ok(Json(serde_json::json!({"session_id": session_id})))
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
    let tag_refs: Vec<&str> = req.tags.iter().map(|s| s.as_str()).collect();
    brain.write().await.log_memory(&req.entry_type, &req.content, &tag_refs)?;
    Ok(Json(serde_json::json!({"status":"logged"})))
}

// ── GRAPH ────────────────────────────────────────────────────────

async fn build_graph(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    let all_chunks = brain.read().await.get_all_chunks()?;
    if all_chunks.is_empty() {
        return Ok(Json(serde_json::json!({"status":"no chunks — run /scan first","nodes":0,"edges":0})));
    }
    let input: Vec<(String,String,String,String)> = all_chunks.iter()
        .map(|c| (c.id.clone(),c.name.clone(),c.content.clone(),c.file_path.clone())).collect();
    let name_to_id: std::collections::HashMap<&str,&str> = input.iter()
        .map(|(id,name,_,_)| (name.as_str(),id.as_str())).collect();
    let detected = CallAnalyzer::detect_edges(&input);
    let mut brain_w = brain.write().await;
    let mut edge_count = 0;
    for edge in &detected {
        let fid = match name_to_id.get(edge.from_chunk_name.as_str()) { Some(i) => *i, None => continue };
        let tid = match name_to_id.get(edge.to_chunk_name.as_str())   { Some(i) => *i, None => continue };
        brain_w.upsert_graph_edge(fid,&edge.from_chunk_name,tid,&edge.to_chunk_name,&edge.edge_type.to_string(),&edge.file_path)?;
        edge_count += 1;
    }
    Ok(Json(serde_json::json!({"status":"built","nodes":all_chunks.len(),"new_edges_detected":edge_count})))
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

// ── ERRORS ───────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ErrorSubmitRequest { raw_error: String }

async fn submit_error(State(brain): State<Brain>, Json(req): Json<ErrorSubmitRequest>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(ErrorLinker::new(brain).link_error(&req.raw_error).await?))
}

async fn recent_errors(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.get_recent_errors(20)?))
}

// ── PHASE 3: MULTI-PROJECT ────────────────────────────────────────

async fn list_projects(State(brain): State<Brain>) -> Result<impl IntoResponse, AppError> {
    Ok(Json(brain.read().await.list_projects()?))
}

#[derive(Deserialize)]
struct SwitchProjectRequest { project_id: String }

async fn switch_project(State(brain): State<Brain>, Json(req): Json<SwitchProjectRequest>) -> Result<impl IntoResponse, AppError> {
    brain.write().await.set_active_project(&req.project_id);
    info!("Switched active project to: {}", req.project_id);
    Ok(Json(serde_json::json!({"status":"switched","active_project_id":req.project_id})))
}

// ── ERROR HANDLING ────────────────────────────────────────────────

struct AppError(anyhow::Error);
impl AppError { fn msg(s: impl Into<String>) -> Self { AppError(anyhow::anyhow!(s.into())) } }
impl From<anyhow::Error> for AppError { fn from(e: anyhow::Error) -> Self { AppError(e) } }
impl IntoResponse for AppError {
    fn into_response(self) -> axum::response::Response {
        error!("API error: {}", self.0);
        (StatusCode::INTERNAL_SERVER_ERROR,
         Json(serde_json::json!({"error":self.0.to_string()}))).into_response()
    }
}
