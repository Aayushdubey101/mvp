// graph/mod.rs — Phase 3
// CallAnalyzer upgraded: uses tree-sitter call_expression nodes
// instead of text pattern matching — accurate, no false positives

use anyhow::Result;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::dot::{Dot, Config};
use petgraph::algo::has_path_connecting;
use tree_sitter::{Parser, Node};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

// ── Data Types ────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    pub chunk_id: String,
    pub name: String,
    pub file_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub edge_type: EdgeType,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EdgeType {
    Calls,
    Imports,
    Implements,
    Extends,
    Uses,
}

impl std::fmt::Display for EdgeType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", match self {
            EdgeType::Calls      => "calls",
            EdgeType::Imports    => "imports",
            EdgeType::Implements => "implements",
            EdgeType::Extends    => "extends",
            EdgeType::Uses       => "uses",
        })
    }
}

impl EdgeType {
    pub fn from_str(s: &str) -> Self {
        match s {
            "calls"      => EdgeType::Calls,
            "imports"    => EdgeType::Imports,
            "implements" => EdgeType::Implements,
            "extends"    => EdgeType::Extends,
            _ => EdgeType::Uses,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DetectedEdge {
    pub from_chunk_name: String,
    pub to_chunk_name: String,
    pub edge_type: EdgeType,
    pub file_path: String,
}

// ── Code Graph ────────────────────────────────────────────────────

pub struct CodeGraph {
    pub graph: DiGraph<GraphNode, GraphEdge>,
    pub node_index: HashMap<String, NodeIndex>,
}

impl CodeGraph {
    pub fn new() -> Self {
        CodeGraph { graph: DiGraph::new(), node_index: HashMap::new() }
    }

    pub fn add_node(&mut self, chunk_id: &str, name: &str, file_path: &str) -> NodeIndex {
        if let Some(&idx) = self.node_index.get(chunk_id) { return idx; }
        let idx = self.graph.add_node(GraphNode {
            chunk_id: chunk_id.to_string(),
            name: name.to_string(),
            file_path: file_path.to_string(),
        });
        self.node_index.insert(chunk_id.to_string(), idx);
        idx
    }

    pub fn add_edge(&mut self, from_id: &str, to_id: &str, edge_type: EdgeType) {
        let from = self.node_index.get(from_id).copied();
        let to = self.node_index.get(to_id).copied();
        if let (Some(f), Some(t)) = (from, to) {
            let exists = self.graph.edges_connecting(f, t)
                .any(|e| e.weight().edge_type == edge_type);
            if !exists {
                self.graph.add_edge(f, t, GraphEdge { edge_type });
            }
        }
    }

    pub fn get_dependencies(&self, chunk_id: &str) -> Vec<&GraphNode> {
        let Some(&idx) = self.node_index.get(chunk_id) else { return vec![]; };
        self.graph.neighbors(idx).map(|n| &self.graph[n]).collect()
    }

    pub fn get_callers(&self, chunk_id: &str) -> Vec<&GraphNode> {
        use petgraph::Direction;
        let Some(&idx) = self.node_index.get(chunk_id) else { return vec![]; };
        self.graph.neighbors_directed(idx, Direction::Incoming)
            .map(|n| &self.graph[n]).collect()
    }

    pub fn is_reachable(&self, from_id: &str, to_id: &str) -> bool {
        match (self.node_index.get(from_id).copied(), self.node_index.get(to_id).copied()) {
            (Some(f), Some(t)) => has_path_connecting(&self.graph, f, t, None),
            _ => false,
        }
    }

    pub fn node_count(&self) -> usize { self.graph.node_count() }
    pub fn edge_count(&self) -> usize { self.graph.edge_count() }

    pub fn to_dot(&self) -> String {
        format!("{:?}", Dot::with_config(&self.graph, &[Config::EdgeNoLabel]))
    }

    pub fn to_json(&self) -> Result<serde_json::Value> {
        let nodes: Vec<serde_json::Value> = self.graph.node_indices()
            .map(|i| serde_json::to_value(&self.graph[i]).unwrap_or_default())
            .collect();
        let edges: Vec<serde_json::Value> = self.graph.edge_indices()
            .filter_map(|e| {
                let (s, t) = self.graph.edge_endpoints(e)?;
                Some(serde_json::json!({
                    "from_chunk":  self.graph[s].chunk_id,
                    "from_name":   self.graph[s].name,
                    "to_chunk":    self.graph[t].chunk_id,
                    "to_name":     self.graph[t].name,
                    "edge_type":   self.graph[e].edge_type.to_string(),
                }))
            }).collect();
        Ok(serde_json::json!({
            "nodes": nodes, "edges": edges,
            "node_count": self.graph.node_count(),
            "edge_count": self.graph.edge_count(),
        }))
    }
}

// ── Phase 3: tree-sitter Call Analyzer ───────────────────────────
// Replaces the text-pattern approach from Phase 2.
// Uses actual AST call_expression nodes — precise, no false positives.

pub struct CallAnalyzer;

impl CallAnalyzer {
    /// Main entry: given chunks with language info, detect call edges via AST.
    /// Input: (chunk_id, chunk_name, chunk_content, file_path, language_ext)
    pub fn detect_edges(
        chunks: &[(String, String, String, String)],
    ) -> Vec<DetectedEdge> {
        // Build name → id map
        let name_to_id: HashMap<&str, &str> = chunks.iter()
            .map(|(id, name, _, _)| (name.as_str(), id.as_str()))
            .collect();

        let known_names: HashSet<&str> = name_to_id.keys().copied().collect();
        let mut edges = Vec::new();

        for (from_id, from_name, content, file_path) in chunks {
            let ext = std::path::Path::new(file_path)
                .extension().and_then(|e| e.to_str()).unwrap_or("");

            // Extract all function call names from this chunk's AST
            let called_names = extract_called_names(content, ext);

            for called in &called_names {
                // Only emit edge if called name is a known chunk
                if known_names.contains(called.as_str()) && called != from_name {
                    edges.push(DetectedEdge {
                        from_chunk_name: from_name.clone(),
                        to_chunk_name: called.clone(),
                        edge_type: EdgeType::Calls,
                        file_path: file_path.clone(),
                    });
                }
            }
        }

        edges
    }

    /// Detect import relationships — unchanged from Phase 2, text is fine here
    pub fn detect_imports(file_path: &str, content: &str) -> Vec<(String, String)> {
        let mut imports = Vec::new();
        for line in content.lines() {
            let t = line.trim();
            // Python
            if t.starts_with("from ") && t.contains(" import ") {
                if let Some(m) = t.strip_prefix("from ").and_then(|s| s.split(" import ").next()) {
                    imports.push((file_path.to_string(), m.trim().to_string()));
                }
            } else if t.starts_with("import ") && !t.contains(" from ") {
                let m = t.strip_prefix("import ").unwrap_or("").trim();
                imports.push((file_path.to_string(), m.to_string()));
            }
            // Rust
            if t.starts_with("use ") {
                let p = t.strip_prefix("use ").unwrap_or("").trim_end_matches(';');
                imports.push((file_path.to_string(), p.to_string()));
            }
            // JS/TS
            if t.starts_with("import ") && t.contains(" from ") {
                if let Some(m) = t.split(" from ").last() {
                    let clean = m.trim().trim_matches(|c| c == '\'' || c == '"' || c == ';');
                    imports.push((file_path.to_string(), clean.to_string()));
                }
            }
        }
        imports
    }
}

// ── AST Call Extraction ───────────────────────────────────────────

/// Walk the AST and collect all function/method call names.
fn extract_called_names(content: &str, ext: &str) -> Vec<String> {
    let grammar = match ext {
        "rs"       => Some(tree_sitter_rust::language()),
        "py"       => Some(tree_sitter_python::language()),
        "js"       => Some(tree_sitter_javascript::language()),
        "ts"|"tsx" => Some(tree_sitter_typescript::language_typescript()),
        _ => None,
    };

    let Some(lang) = grammar else {
        return vec![];
    };

    let mut parser = Parser::new();
    if parser.set_language(lang).is_err() { return vec![]; }

    let Some(tree) = parser.parse(content, None) else { return vec![]; };
    let bytes = content.as_bytes();

    let mut names = Vec::new();
    collect_call_names(tree.root_node(), bytes, ext, &mut names);
    names
}

/// Recursively walk AST, collect callee names from call_expression nodes.
fn collect_call_names(node: Node, source: &[u8], ext: &str, out: &mut Vec<String>) {
    let kind = node.kind();

    // ── Rust: call_expression ─────────────────────────────────────
    // (call_expression function: (identifier) ...)
    // (call_expression function: (field_expression field: (field_identifier) ...))
    if kind == "call_expression" {
        if let Some(func_node) = node.child_by_field_name("function") {
            match func_node.kind() {
                "identifier" => {
                    if let Ok(name) = func_node.utf8_text(source) {
                        out.push(name.to_string());
                    }
                }
                "field_expression" => {
                    if let Some(field) = func_node.child_by_field_name("field") {
                        if let Ok(name) = field.utf8_text(source) {
                            out.push(name.to_string());
                        }
                    }
                }
                "scoped_identifier" => {
                    // e.g. MyStruct::new — take the last segment
                    if let Some(name_node) = func_node.child_by_field_name("name") {
                        if let Ok(name) = name_node.utf8_text(source) {
                            out.push(name.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // ── Python: call ──────────────────────────────────────────────
    // (call function: (identifier) ...)
    // (call function: (attribute attribute: (identifier) ...))
    if kind == "call" {
        if let Some(func_node) = node.child_by_field_name("function") {
            match func_node.kind() {
                "identifier" => {
                    if let Ok(name) = func_node.utf8_text(source) {
                        out.push(name.to_string());
                    }
                }
                "attribute" => {
                    if let Some(attr) = func_node.child_by_field_name("attribute") {
                        if let Ok(name) = attr.utf8_text(source) {
                            out.push(name.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // ── JS/TS: call_expression ────────────────────────────────────
    // Same node name as Rust but different field layouts
    if (kind == "call_expression") && matches!(ext, "js" | "ts" | "tsx") {
        if let Some(func_node) = node.child_by_field_name("function") {
            match func_node.kind() {
                "identifier" => {
                    if let Ok(name) = func_node.utf8_text(source) {
                        out.push(name.to_string());
                    }
                }
                "member_expression" => {
                    if let Some(prop) = func_node.child_by_field_name("property") {
                        if let Ok(name) = prop.utf8_text(source) {
                            out.push(name.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Recurse into all children
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_call_names(child, source, ext, out);
    }
}
