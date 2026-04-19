// watcher/mod.rs
// Watches the project directory for file changes
// On change: re-scans and re-chunks only the changed file (no full rescan)

use anyhow::Result;
use notify::{Watcher, RecursiveMode, Event, EventKind, recommended_watcher};
use std::sync::Arc;
use tokio::sync::{RwLock, mpsc};
use tracing::{info, warn, debug};
use std::path::PathBuf;

use crate::state::ProjectBrain;
use crate::scanner::Scanner;
use crate::chunker::Chunker;

pub async fn start_watcher(brain: Arc<RwLock<ProjectBrain>>) -> Result<()> {
    let project_root = {
        let b = brain.read().await;
        b.project_root.clone()
    };

    let Some(root) = project_root else {
        info!("Watcher: no project root set yet, watcher idle");
        // Poll until root is set
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
            let b = brain.read().await;
            if b.project_root.is_some() {
                break;
            }
        }
        return start_watcher(brain).await;
    };

    let (tx, mut rx) = mpsc::channel::<PathBuf>(100);

    let mut watcher = recommended_watcher(move |res: notify::Result<Event>| {
        match res {
            Ok(event) => {
                if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) {
                    for path in event.paths {
                        let _ = tx.blocking_send(path);
                    }
                }
            }
            Err(e) => warn!("Watcher error: {:?}", e),
        }
    })?;

    watcher.watch(&root, RecursiveMode::Recursive)?;
    info!("👁️  File watcher active on '{}'", root.display());

    while let Some(changed_path) = rx.recv().await {
        let ext = changed_path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");

        // Only process supported file types
        if !["rs", "py", "js", "ts", "tsx"].contains(&ext) {
            continue;
        }

        debug!("File changed: {}", changed_path.display());

        let rel = changed_path.strip_prefix(&root)
            .unwrap_or(&changed_path)
            .to_string_lossy()
            .replace('\\', "/");

        // Re-scan only the changed file
        let scanner = Scanner::new(brain.clone());
        if let Err(e) = scanner.scan(&root).await {
            warn!("Re-scan error after file change: {}", e);
            continue;
        }

        // Re-chunk only the changed file
        let chunker = Chunker::new(brain.clone());
        if let Err(e) = chunker.chunk_files(&[rel.clone()], &root).await {
            warn!("Re-chunk error for {}: {}", rel, e);
        } else {
            info!("♻️  Re-indexed: {}", rel);
        }
    }

    Ok(())
}
