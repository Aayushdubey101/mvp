// embedding/mod.rs — Phase 4
// Stores float32 embeddings for each chunk in SQLite as BLOB
// Cosine similarity search replaces the LIKE-based name search
// Embeddings are computed by Python Brain and pushed via /chunks/embed
// Rust stores + queries them — no ML dependency in Rust

use anyhow::Result;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkEmbedding {
    pub chunk_id: String,
    pub project_id: String,
    pub embedding: Vec<f32>,   // 384-dim from all-MiniLM-L6-v2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarChunk {
    pub chunk_id: String,
    pub chunk_name: String,
    pub file_path: String,
    pub similarity: f32,
    pub start_line: usize,
    pub end_line: usize,
}

pub fn ensure_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS chunk_embeddings (
            chunk_id   TEXT NOT NULL,
            project_id TEXT NOT NULL,
            embedding  BLOB NOT NULL,
            PRIMARY KEY (chunk_id, project_id)
        );
        CREATE INDEX IF NOT EXISTS idx_emb_project ON chunk_embeddings(project_id);
    ")?;
    Ok(())
}

pub fn upsert_embedding(conn: &Connection, emb: &ChunkEmbedding) -> Result<()> {
    let bytes = floats_to_bytes(&emb.embedding);
    conn.execute(
        "INSERT OR REPLACE INTO chunk_embeddings (chunk_id, project_id, embedding)
         VALUES (?1, ?2, ?3)",
        params![emb.chunk_id, emb.project_id, bytes],
    )?;
    Ok(())
}

/// Cosine similarity search over all embeddings for a project
pub fn find_similar(
    conn: &Connection,
    query_embedding: &[f32],
    project_id: &str,
    top_k: usize,
) -> Result<Vec<SimilarChunk>> {
    let mut stmt = conn.prepare(
        "SELECT ce.chunk_id, ce.embedding, cc.name, cc.file_path, cc.start_line, cc.end_line
         FROM chunk_embeddings ce
         JOIN code_chunks cc ON ce.chunk_id = cc.id AND ce.project_id = cc.project_id
         WHERE ce.project_id = ?1"
    )?;

    let mut scored: Vec<(f32, SimilarChunk)> = stmt.query_map(params![project_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Vec<u8>>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
        ))
    })?
    .filter_map(|r| r.ok())
    .filter_map(|(chunk_id, bytes, name, file_path, sl, el)| {
        let chunk_emb = bytes_to_floats(&bytes);
        let sim = cosine_similarity(query_embedding, &chunk_emb);
        Some((sim, SimilarChunk {
            chunk_id, chunk_name: name, file_path, similarity: sim,
            start_line: sl as usize, end_line: el as usize,
        }))
    })
    .collect();

    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(top_k);
    Ok(scored.into_iter().map(|(_, s)| s).collect())
}

// ── Math ──────────────────────────────────────────────────────────

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() { return 0.0; }
    let dot:   f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let mag_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let mag_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if mag_a == 0.0 || mag_b == 0.0 { return 0.0; }
    (dot / (mag_a * mag_b)).clamp(-1.0, 1.0)
}

pub fn floats_to_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

pub fn bytes_to_floats(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}
