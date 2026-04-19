// scanner/mod.rs — Phase 3: project_id aware
use anyhow::Result;
use walkdir::WalkDir;
use sha2::{Sha256, Digest};
use chrono::Utc;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, debug, warn};

use crate::state::{ProjectBrain, ProjectFile, Language};

const IGNORED_DIRS: &[&str] = &[
    "node_modules", ".git", "target", "__pycache__",
    ".venv", "venv", "dist", "build", ".next", ".cache",
];
const SUPPORTED_EXTENSIONS: &[&str] = &["rs","py","js","ts","tsx","jsx"];

pub struct Scanner { brain: Arc<RwLock<ProjectBrain>> }

impl Scanner {
    pub fn new(brain: Arc<RwLock<ProjectBrain>>) -> Self { Scanner { brain } }

    pub async fn scan(&self, root: &Path, project_id: &str) -> Result<ScanResult> {
        info!("🔍 Scanner: project='{}' root='{}'", project_id, root.display());

        let existing_files = {
            let brain = self.brain.read().await;
            brain.get_all_files()?
        };
        let known: std::collections::HashMap<String, String> = existing_files
            .into_iter().map(|f| (f.path, f.hash)).collect();

        let mut result = ScanResult::default();

        for entry in WalkDir::new(root)
            .into_iter()
            .filter_entry(|e| !is_ignored(e.path()))
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let path = entry.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !SUPPORTED_EXTENSIONS.contains(&ext) { continue; }

            let content = match std::fs::read_to_string(path) {
                Ok(c) => c,
                Err(e) => { warn!("Cannot read {:?}: {}", path, e); result.errors += 1; continue; }
            };

            let hash = compute_hash(&content);
            let rel_path = path.strip_prefix(root).unwrap_or(path)
                .to_string_lossy().replace('\\', "/");

            if known.get(&rel_path).map(|h| h == &hash).unwrap_or(false) {
                result.skipped += 1; continue;
            }

            let metadata = std::fs::metadata(path)?;
            let file = ProjectFile {
                path: rel_path.clone(),
                project_id: project_id.to_string(),
                language: Language::from_extension(ext),
                size_bytes: metadata.len(),
                hash,
                last_scanned: Utc::now(),
            };

            { self.brain.write().await.upsert_file(&file)?; }
            result.scanned += 1;
            result.scanned_files.push(rel_path);
            debug!("Indexed: {}", path.display());
        }

        info!("✅ Scanner: {} new, {} skipped, {} errors", result.scanned, result.skipped, result.errors);
        Ok(result)
    }
}

fn is_ignored(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        IGNORED_DIRS.contains(&s.as_ref())
    })
}

pub fn compute_hash(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    hex::encode(hasher.finalize())
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub scanned: usize,
    pub skipped: usize,
    pub errors: usize,
    pub scanned_files: Vec<String>,
}
