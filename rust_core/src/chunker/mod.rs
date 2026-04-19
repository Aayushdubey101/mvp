// chunker/mod.rs — Phase 3: project_id aware, uses AST CallAnalyzer
use anyhow::Result;
use tree_sitter::Parser;
use chrono::Utc;
use uuid::Uuid;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, debug, warn};

use crate::state::{ProjectBrain, CodeChunk, ChunkType, Language};
use crate::scanner::compute_hash;
use crate::graph::CallAnalyzer;

pub struct Chunker { brain: Arc<RwLock<ProjectBrain>> }

impl Chunker {
    pub fn new(brain: Arc<RwLock<ProjectBrain>>) -> Self { Chunker { brain } }

    pub async fn chunk_files(
        &self,
        file_paths: &[String],
        project_root: &std::path::Path,
        project_id: &str,
    ) -> Result<usize> {
        let mut total = 0;
        let mut new_chunks: Vec<CodeChunk> = Vec::new();

        for rel_path in file_paths {
            let abs = project_root.join(rel_path.replace('/', std::path::MAIN_SEPARATOR_STR));
            let content = match std::fs::read_to_string(&abs) {
                Ok(c) => c,
                Err(e) => { warn!("Chunker: {}: {}", rel_path, e); continue; }
            };
            let ext = std::path::Path::new(rel_path).extension()
                .and_then(|e| e.to_str()).unwrap_or("");
            let language = Language::from_extension(ext);
            let chunks = self.extract_chunks(rel_path, &content, &language, project_id)?;
            let n = chunks.len();
            {
                let mut brain = self.brain.write().await;
                for c in &chunks { brain.upsert_chunk(c)?; }
            }
            new_chunks.extend(chunks);
            debug!("Chunked '{}': {} chunks", rel_path, n);
            total += n;
        }

        self.build_call_graph(&new_chunks, project_id).await?;
        info!("✅ Chunker: {} total chunks (project={})", total, project_id);
        Ok(total)
    }

    async fn build_call_graph(&self, chunks: &[CodeChunk], project_id: &str) -> Result<()> {
        if chunks.is_empty() { return Ok(()); }

        let input: Vec<(String, String, String, String)> = chunks.iter()
            .map(|c| (c.id.clone(), c.name.clone(), c.content.clone(), c.file_path.clone()))
            .collect();

        // Phase 3: AST-based edge detection
        let edges = CallAnalyzer::detect_edges(&input);
        if edges.is_empty() { return Ok(()); }

        let name_to_id: std::collections::HashMap<&str, &str> = input.iter()
            .map(|(id, name, _, _)| (name.as_str(), id.as_str())).collect();

        let mut brain = self.brain.write().await;
        let mut count = 0;
        for edge in &edges {
            let from_id = match name_to_id.get(edge.from_chunk_name.as_str()) { Some(id) => *id, None => continue };
            let to_id   = match name_to_id.get(edge.to_chunk_name.as_str())   { Some(id) => *id, None => continue };
            brain.upsert_graph_edge(from_id, &edge.from_chunk_name, to_id, &edge.to_chunk_name,
                &edge.edge_type.to_string(), &edge.file_path)?;
            count += 1;
        }
        info!("📊 Graph (AST): {} call edges (project={})", count, project_id);
        Ok(())
    }

    fn extract_chunks(&self, file_path: &str, content: &str, language: &Language, project_id: &str) -> Result<Vec<CodeChunk>> {
        let mut parser = Parser::new();
        let grammar = match language {
            Language::Rust       => Some(tree_sitter_rust::language()),
            Language::Python     => Some(tree_sitter_python::language()),
            Language::JavaScript => Some(tree_sitter_javascript::language()),
            Language::TypeScript => Some(tree_sitter_typescript::language_typescript()),
            _ => None,
        };
        let Some(g) = grammar else {
            return Ok(self.fallback_chunks(file_path, content, language, project_id));
        };
        parser.set_language(g)?;
        let tree = match parser.parse(content, None) {
            Some(t) => t,
            None => return Ok(self.fallback_chunks(file_path, content, language, project_id)),
        };
        let root = tree.root_node();
        let bytes = content.as_bytes();
        let mut chunks = Vec::new();

        for child in root.children(&mut root.walk()) {
            let (ct, name) = match (language, child.kind()) {
                (Language::Rust, "function_item") => (ChunkType::Function, node_name(&child, bytes, "name")),
                (Language::Rust, "struct_item")   => (ChunkType::Struct,   node_name(&child, bytes, "name")),
                (Language::Rust, "impl_item")     => (ChunkType::Impl,     node_name(&child, bytes, "type")),
                (Language::Rust, "trait_item")    => (ChunkType::Trait,    node_name(&child, bytes, "name")),
                (Language::Rust, "enum_item")     => (ChunkType::Enum,     node_name(&child, bytes, "name")),
                (Language::Python, "function_definition") => (ChunkType::Function, node_name(&child, bytes, "name")),
                (Language::Python, "class_definition")    => (ChunkType::Class,    node_name(&child, bytes, "name")),
                (_, "function_declaration") | (_, "function_expression") | (_, "arrow_function") =>
                    (ChunkType::Function, node_name(&child, bytes, "name")),
                (_, "class_declaration") => (ChunkType::Class, node_name(&child, bytes, "name")),
                _ => continue,
            };
            let chunk_content = &content[child.byte_range()];
            chunks.push(CodeChunk {
                id: Uuid::new_v4().to_string(),
                project_id: project_id.to_string(),
                file_path: file_path.to_string(),
                chunk_type: ct, name,
                content: chunk_content.to_string(),
                start_line: child.start_position().row + 1,
                end_line: child.end_position().row + 1,
                hash: compute_hash(chunk_content),
                language: language.clone(),
                created_at: Utc::now(),
            });
        }
        Ok(chunks)
    }

    fn fallback_chunks(&self, file_path: &str, content: &str, language: &Language, project_id: &str) -> Vec<CodeChunk> {
        let lines: Vec<&str> = content.lines().collect();
        lines.chunks(50).enumerate().map(|(i, cl)| {
            let c = cl.join("\n");
            let h = compute_hash(&c);
            CodeChunk {
                id: Uuid::new_v4().to_string(),
                project_id: project_id.to_string(),
                file_path: file_path.to_string(),
                chunk_type: ChunkType::Unknown,
                name: format!("block_{}", i + 1),
                content: c, hash: h,
                start_line: i * 50 + 1, end_line: (i + 1) * 50,
                language: language.clone(), created_at: Utc::now(),
            }
        }).collect()
    }
}

fn node_name(node: &tree_sitter::Node, src: &[u8], field: &str) -> String {
    node.child_by_field_name(field)
        .and_then(|n| n.utf8_text(src).ok())
        .unwrap_or("<anonymous>").to_string()
}
