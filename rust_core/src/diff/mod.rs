// diff/mod.rs — Phase 4
// Diff-aware Guardian support: compute which lines changed between
// old and new content, so Guardian only validates the delta.
// Also used for graph export utilities.

use similar::{ChangeTag, TextDiff};
use serde::{Deserialize, Serialize};

/// A single changed hunk
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffHunk {
    pub old_start: usize,
    pub old_end: usize,
    pub new_start: usize,
    pub new_end: usize,
    pub added_lines: Vec<String>,
    pub removed_lines: Vec<String>,
    pub context_lines: Vec<String>,
}

/// Full diff result between two versions of a file
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDiff {
    pub file_path: String,
    pub total_added: usize,
    pub total_removed: usize,
    pub hunks: Vec<DiffHunk>,
    pub unified_diff: String,
}

/// Compute a structured diff between old and new content
pub fn compute_diff(file_path: &str, old: &str, new_content: &str) -> FileDiff {
    let diff = TextDiff::from_lines(old, new_content);
    let mut hunks = Vec::new();
    let mut total_added = 0;
    let mut total_removed = 0;
    let mut unified_lines: Vec<String> = Vec::new();

    for group in diff.grouped_ops(3) {
        let mut added_lines = Vec::new();
        let mut removed_lines = Vec::new();
        let mut context_lines = Vec::new();
        let mut old_start = usize::MAX;
        let mut old_end = 0;
        let mut new_start = usize::MAX;
        let mut new_end = 0;

        for op in &group {
            for change in diff.iter_changes(op) {
                let line = change.value().to_string();
                match change.tag() {
                    ChangeTag::Delete => {
                        removed_lines.push(line.clone());
                        total_removed += 1;
                        unified_lines.push(format!("-{}", line.trim_end()));
                        let idx = change.old_index().unwrap_or(0);
                        old_start = old_start.min(idx);
                        old_end = old_end.max(idx);
                    }
                    ChangeTag::Insert => {
                        added_lines.push(line.clone());
                        total_added += 1;
                        unified_lines.push(format!("+{}", line.trim_end()));
                        let idx = change.new_index().unwrap_or(0);
                        new_start = new_start.min(idx);
                        new_end = new_end.max(idx);
                    }
                    ChangeTag::Equal => {
                        context_lines.push(line.clone());
                        unified_lines.push(format!(" {}", line.trim_end()));
                    }
                }
            }
        }

        if !added_lines.is_empty() || !removed_lines.is_empty() {
            hunks.push(DiffHunk {
                old_start: if old_start == usize::MAX { 0 } else { old_start + 1 },
                old_end: old_end + 1,
                new_start: if new_start == usize::MAX { 0 } else { new_start + 1 },
                new_end: new_end + 1,
                added_lines,
                removed_lines,
                context_lines,
            });
        }
    }

    FileDiff {
        file_path: file_path.to_string(),
        total_added,
        total_removed,
        hunks,
        unified_diff: unified_lines.join("\n"),
    }
}

/// Extract only the changed lines from a diff for Guardian validation
/// Returns a compact string showing just what changed
pub fn extract_changed_content(diff: &FileDiff) -> String {
    if diff.hunks.is_empty() {
        return "No changes detected".to_string();
    }

    let mut out = format!(
        "DIFF SUMMARY: {} lines added, {} lines removed in {}\n\n",
        diff.total_added, diff.total_removed, diff.file_path
    );

    for (i, hunk) in diff.hunks.iter().enumerate() {
        out.push_str(&format!(
            "--- Hunk {} (lines {}-{} → {}-{}) ---\n",
            i + 1, hunk.old_start, hunk.old_end, hunk.new_start, hunk.new_end
        ));
        for line in &hunk.removed_lines {
            out.push_str(&format!("- {}", line));
        }
        for line in &hunk.added_lines {
            out.push_str(&format!("+ {}", line));
        }
        out.push('\n');
    }
    out
}

// ── Graph Export ──────────────────────────────────────────────────

/// Convert graph JSON to DOT format for Graphviz
pub fn graph_to_dot(nodes: &[serde_json::Value], edges: &[serde_json::Value]) -> String {
    let mut dot = String::from("digraph mvp_codebase {\n");
    dot.push_str("  rankdir=LR;\n");
    dot.push_str("  node [shape=box, style=filled, fillcolor=\"#0d1117\", fontcolor=\"#c9d1d9\", fontname=\"monospace\"];\n");
    dot.push_str("  edge [color=\"#00e5a0\"];\n\n");

    // Nodes
    for node in nodes {
        let id = sanitize_dot_id(node["chunk_id"].as_str().unwrap_or("?"));
        let name = node["chunk_name"].as_str()
            .or_else(|| node["name"].as_str())
            .unwrap_or("?");
        let file = node["file_path"].as_str().unwrap_or("");
        let label = format!("{}\\n{}", name, shorten_path(file));
        dot.push_str(&format!("  {} [label=\"{}\"];\n", id, label));
    }

    dot.push('\n');

    // Edges
    for edge in edges {
        let from = sanitize_dot_id(edge["from_chunk_id"].as_str().unwrap_or("?"));
        let to   = sanitize_dot_id(edge["to_chunk_id"].as_str().unwrap_or("?"));
        let etype = edge["edge_type"].as_str().unwrap_or("uses");
        let color = match etype {
            "calls"      => "#00e5a0",
            "imports"    => "#0066ff",
            "implements" => "#a855f7",
            "extends"    => "#f59e0b",
            _            => "#586069",
        };
        dot.push_str(&format!(
            "  {} -> {} [label=\"{}\", color=\"{}\"];\n",
            from, to, etype, color
        ));
    }

    dot.push_str("}\n");
    dot
}

fn sanitize_dot_id(s: &str) -> String {
    format!("n_{}", s.replace('-', "_").chars().take(32).collect::<String>())
}

fn shorten_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() <= 2 { return path.to_string(); }
    format!(".../{}", parts[parts.len()-1])
}
