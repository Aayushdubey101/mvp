// error_linker/mod.rs — Phase 3: project_id aware
use anyhow::Result;
use regex::Regex;
use uuid::Uuid;
use chrono::Utc;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, debug};
use crate::state::{ProjectBrain, RuntimeError};

pub struct ErrorLinker { brain: Arc<RwLock<ProjectBrain>> }

impl ErrorLinker {
    pub fn new(brain: Arc<RwLock<ProjectBrain>>) -> Self { ErrorLinker { brain } }

    pub async fn link_error(&self, raw_error: &str) -> Result<RuntimeError> {
        let parsed = parse_error(raw_error);
        let project_id = {
            let b = self.brain.read().await;
            b.active_project_id.clone().unwrap_or_else(|| "global".to_string())
        };

        let mut error = RuntimeError {
            id: Uuid::new_v4().to_string(),
            project_id: project_id.clone(),
            raw_error: raw_error.to_string(),
            error_type: parsed.error_type.clone(),
            matched_chunk_id: None,
            matched_chunk_name: None,
            matched_file: parsed.file_path.clone(),
            matched_line: parsed.line_number,
            created_at: Utc::now(),
        };

        // Match by file + line
        if let (Some(file), Some(line)) = (&parsed.file_path, parsed.line_number) {
            let b = self.brain.read().await;
            if let Ok(chunks) = b.get_chunks_for_file(file) {
                for chunk in &chunks {
                    if chunk.start_line <= line && line <= chunk.end_line {
                        error.matched_chunk_id   = Some(chunk.id.clone());
                        error.matched_chunk_name = Some(chunk.name.clone());
                        debug!("Linked {}:{} → chunk '{}'", file, line, chunk.name);
                        break;
                    }
                }
            }
        }

        // Fallback: match by function name
        if error.matched_chunk_id.is_none() {
            if let Some(ref fn_name) = parsed.function_name {
                let b = self.brain.read().await;
                if let Ok(chunks) = b.search_chunks_by_name(fn_name) {
                    if let Some(chunk) = chunks.first() {
                        error.matched_chunk_id   = Some(chunk.id.clone());
                        error.matched_chunk_name = Some(chunk.name.clone());
                        error.matched_file       = Some(chunk.file_path.clone());
                    }
                }
            }
        }

        info!("RuntimeError: type='{}' chunk={:?}", error.error_type, error.matched_chunk_name);
        self.brain.write().await.store_runtime_error(&error)?;
        Ok(error)
    }
}

#[derive(Debug, Default)]
struct ParsedError {
    error_type: String,
    file_path: Option<String>,
    line_number: Option<usize>,
    function_name: Option<String>,
}

fn parse_error(raw: &str) -> ParsedError {
    let mut p = ParsedError { error_type: classify(raw), ..Default::default() };

    if let Ok(re) = Regex::new(r"--> ([^:]+):(\d+):\d+") {
        if let Some(cap) = re.captures(raw) {
            p.file_path   = Some(cap[1].to_string());
            p.line_number = cap[2].parse().ok();
        }
    }
    if let Ok(re) = Regex::new(r#"File "([^"]+)", line (\d+), in (\w+)"#) {
        if let Some(cap) = re.captures(raw) {
            p.file_path     = Some(cap[1].to_string());
            p.line_number   = cap[2].parse().ok();
            p.function_name = Some(cap[3].to_string());
        }
    }
    if let Ok(re) = Regex::new(r"at (\w+) \(([^:]+):(\d+):\d+\)") {
        if let Some(cap) = re.captures(raw) {
            p.function_name = Some(cap[1].to_string());
            p.file_path     = Some(cap[2].to_string());
            p.line_number   = cap[3].parse().ok();
        }
    }
    p
}

fn classify(raw: &str) -> String {
    let l = raw.to_lowercase();
    if l.contains("panic")      { return "panic".into(); }
    if l.contains("traceback")  { return "python_exception".into(); }
    if l.contains("syntaxerror"){ return "syntax_error".into(); }
    if l.contains("typeerror")  { return "type_error".into(); }
    if l.contains("cannot find"){ return "missing_symbol".into(); }
    if l.contains("error[e")    { return "rust_compile_error".into(); }
    if l.contains("error")      { return "generic_error".into(); }
    "unknown".into()
}
