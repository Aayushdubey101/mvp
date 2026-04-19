// state/mod.rs — Phase 3
// Multi-project support: all tables now include project_id column
// Brain tracks multiple projects in the same SQLite file
// Active project is set per-scan via set_active_project()

use anyhow::Result;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};
use uuid::Uuid;
use std::path::PathBuf;
use tracing::{info, debug};

// ── Core Data Types ───────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeChunk {
    pub id: String,
    pub project_id: String,   // Phase 3: multi-project
    pub file_path: String,
    pub chunk_type: ChunkType,
    pub name: String,
    pub content: String,
    pub start_line: usize,
    pub end_line: usize,
    pub hash: String,
    pub language: Language,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ChunkType {
    Function, Struct, Class, Module, Impl, Trait, Enum, Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Rust, Python, JavaScript, TypeScript, Unknown,
}

impl Language {
    pub fn from_extension(ext: &str) -> Self {
        match ext {
            "rs" => Language::Rust, "py" => Language::Python,
            "js" => Language::JavaScript, "ts" | "tsx" => Language::TypeScript,
            _ => Language::Unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectFile {
    pub path: String,
    pub project_id: String,
    pub language: Language,
    pub size_bytes: u64,
    pub hash: String,
    pub last_scanned: DateTime<Utc>,
}

/// Phase 3: Project registry entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub project_id: String,
    pub name: String,
    pub root_path: String,
    pub created_at: DateTime<Utc>,
    pub last_scanned: Option<DateTime<Utc>>,
    pub file_count: i64,
    pub chunk_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSession {
    pub session_id: String,
    pub project_id: String,
    pub task_description: String,
    pub agent_type: String,
    pub status: SessionStatus,
    pub context_snapshot: String,
    pub reasoning_log: Vec<String>,
    pub progress_notes: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus { Active, Paused, Completed, Failed }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeError {
    pub id: String,
    pub project_id: String,
    pub raw_error: String,
    pub error_type: String,
    pub matched_chunk_id: Option<String>,
    pub matched_chunk_name: Option<String>,
    pub matched_file: Option<String>,
    pub matched_line: Option<usize>,
    pub created_at: DateTime<Utc>,
}

// ── Project Brain ─────────────────────────────────────────────────

pub struct ProjectBrain {
    pub conn: Connection,
    pub project_root: Option<PathBuf>,
    pub active_project_id: Option<String>,  // Phase 3
}

impl ProjectBrain {
    pub async fn new(db_path: &str) -> Result<Self> {
        let conn = Connection::open(db_path)?;
        let mut brain = ProjectBrain {
            conn,
            project_root: None,
            active_project_id: None,
        };
        brain.initialize_schema()?;
        info!("ProjectBrain v0.3.0: SQLite schema ready at '{}'", db_path);
        Ok(brain)
    }

    fn initialize_schema(&mut self) -> Result<()> {
        self.conn.execute_batch("
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;

            -- Phase 3: project registry
            CREATE TABLE IF NOT EXISTS projects (
                project_id   TEXT PRIMARY KEY,
                name         TEXT NOT NULL,
                root_path    TEXT NOT NULL UNIQUE,
                created_at   TEXT NOT NULL,
                last_scanned TEXT
            );

            CREATE TABLE IF NOT EXISTS project_files (
                path         TEXT NOT NULL,
                project_id   TEXT NOT NULL,
                language     TEXT NOT NULL,
                size_bytes   INTEGER NOT NULL,
                hash         TEXT NOT NULL,
                last_scanned TEXT NOT NULL,
                PRIMARY KEY (path, project_id),
                FOREIGN KEY (project_id) REFERENCES projects(project_id)
            );

            CREATE TABLE IF NOT EXISTS code_chunks (
                id           TEXT PRIMARY KEY,
                project_id   TEXT NOT NULL,
                file_path    TEXT NOT NULL,
                chunk_type   TEXT NOT NULL,
                name         TEXT NOT NULL,
                content      TEXT NOT NULL,
                start_line   INTEGER NOT NULL,
                end_line     INTEGER NOT NULL,
                hash         TEXT NOT NULL,
                language     TEXT NOT NULL,
                created_at   TEXT NOT NULL,
                FOREIGN KEY (project_id) REFERENCES projects(project_id)
            );

            CREATE TABLE IF NOT EXISTS agent_sessions (
                session_id        TEXT PRIMARY KEY,
                project_id        TEXT NOT NULL,
                task_description  TEXT NOT NULL,
                agent_type        TEXT NOT NULL,
                status            TEXT NOT NULL,
                context_snapshot  TEXT NOT NULL,
                reasoning_log     TEXT NOT NULL,
                progress_notes    TEXT NOT NULL,
                created_at        TEXT NOT NULL,
                updated_at        TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS graph_edges (
                id               INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id       TEXT NOT NULL,
                from_chunk_id    TEXT NOT NULL,
                from_chunk_name  TEXT NOT NULL,
                to_chunk_id      TEXT NOT NULL,
                to_chunk_name    TEXT NOT NULL,
                edge_type        TEXT NOT NULL,
                file_path        TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS memory_log (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id   TEXT NOT NULL,
                entry_type   TEXT NOT NULL,
                content      TEXT NOT NULL,
                tags         TEXT NOT NULL,
                created_at   TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS runtime_errors (
                id                  TEXT PRIMARY KEY,
                project_id          TEXT NOT NULL,
                raw_error           TEXT NOT NULL,
                error_type          TEXT NOT NULL,
                matched_chunk_id    TEXT,
                matched_chunk_name  TEXT,
                matched_file        TEXT,
                matched_line        INTEGER,
                created_at          TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_chunks_project  ON code_chunks(project_id);
            CREATE INDEX IF NOT EXISTS idx_chunks_file     ON code_chunks(file_path);
            CREATE INDEX IF NOT EXISTS idx_chunks_name     ON code_chunks(name);
            CREATE INDEX IF NOT EXISTS idx_sessions_status ON agent_sessions(status, project_id);
            CREATE INDEX IF NOT EXISTS idx_graph_from      ON graph_edges(from_chunk_id, project_id);
            CREATE INDEX IF NOT EXISTS idx_graph_to        ON graph_edges(to_chunk_id, project_id);
        ")?;
        Ok(())
    }

    // ── PROJECT REGISTRY (Phase 3) ────────────────────────────────

    /// Register or return existing project for a root path
    pub fn register_project(&mut self, root_path: &str) -> Result<String> {
        // Check if already registered
        let existing: Option<String> = self.conn.query_row(
            "SELECT project_id FROM projects WHERE root_path = ?1",
            params![root_path],
            |r| r.get(0),
        ).ok();

        if let Some(id) = existing {
            debug!("Project already registered: {}", id);
            return Ok(id);
        }

        let project_id = Uuid::new_v4().to_string();
        let name = std::path::Path::new(root_path)
            .file_name().and_then(|n| n.to_str())
            .unwrap_or("unknown").to_string();

        self.conn.execute(
            "INSERT INTO projects (project_id, name, root_path, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![project_id, name, root_path, Utc::now().to_rfc3339()],
        )?;
        info!("New project registered: '{}' ({})", name, project_id);
        Ok(project_id)
    }

    pub fn set_active_project(&mut self, project_id: &str) {
        self.active_project_id = Some(project_id.to_string());
    }

    pub fn active_project(&self) -> Result<&str> {
        self.active_project_id.as_deref()
            .ok_or_else(|| anyhow::anyhow!("No active project set — call /scan first"))
    }

    pub fn touch_project_scan(&mut self, project_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE projects SET last_scanned = ?1 WHERE project_id = ?2",
            params![Utc::now().to_rfc3339(), project_id],
        )?;
        Ok(())
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.project_id, p.name, p.root_path, p.created_at, p.last_scanned,
                    (SELECT COUNT(*) FROM project_files f WHERE f.project_id = p.project_id),
                    (SELECT COUNT(*) FROM code_chunks  c WHERE c.project_id = p.project_id)
             FROM projects p ORDER BY p.created_at DESC"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ProjectRecord {
                project_id:   row.get(0)?,
                name:         row.get(1)?,
                root_path:    row.get(2)?,
                created_at:   {
                    let s: String = row.get(3)?;
                    DateTime::parse_from_rfc3339(&s).map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now())
                },
                last_scanned: {
                    let s: Option<String> = row.get(4)?;
                    s.and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                        .map(|d| d.with_timezone(&Utc))
                },
                file_count:  row.get(5)?,
                chunk_count: row.get(6)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    // ── FILE OPERATIONS ──────────────────────────────────────────

    pub fn upsert_file(&mut self, file: &ProjectFile) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO project_files
             (path, project_id, language, size_bytes, hash, last_scanned)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                file.path,
                file.project_id,
                serde_json::to_string(&file.language)?,
                file.size_bytes as i64,
                file.hash,
                file.last_scanned.to_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn get_all_files(&self) -> Result<Vec<ProjectFile>> {
        let pid = self.active_project()?;
        let mut stmt = self.conn.prepare(
            "SELECT path, project_id, language, size_bytes, hash, last_scanned
             FROM project_files WHERE project_id = ?1"
        )?;
        let rows = stmt.query_map(params![pid], |row| {
            Ok((
                row.get::<_, String>(0)?, row.get::<_, String>(1)?,
                row.get::<_, String>(2)?, row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?, row.get::<_, String>(5)?,
            ))
        })?;
        Ok(rows.filter_map(|r| r.ok()).map(|(path, pid, lang, size, hash, scanned)| {
            ProjectFile {
                path, project_id: pid,
                language: serde_json::from_str(&lang).unwrap_or(Language::Unknown),
                size_bytes: size as u64, hash,
                last_scanned: DateTime::parse_from_rfc3339(&scanned)
                    .map(|d| d.with_timezone(&Utc)).unwrap_or_else(|_| Utc::now()),
            }
        }).collect())
    }

    // ── CHUNK OPERATIONS ─────────────────────────────────────────

    pub fn upsert_chunk(&mut self, chunk: &CodeChunk) -> Result<()> {
        let exists: bool = self.conn.query_row(
            "SELECT COUNT(*) FROM code_chunks WHERE hash = ?1 AND project_id = ?2",
            params![chunk.hash, chunk.project_id],
            |r| r.get::<_, i64>(0),
        ).unwrap_or(0) > 0;

        if exists { debug!("Chunk '{}' unchanged", chunk.name); return Ok(()); }

        self.conn.execute(
            "INSERT OR REPLACE INTO code_chunks
             (id, project_id, file_path, chunk_type, name, content, start_line, end_line, hash, language, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                chunk.id, chunk.project_id, chunk.file_path,
                serde_json::to_string(&chunk.chunk_type)?,
                chunk.name, chunk.content,
                chunk.start_line as i64, chunk.end_line as i64,
                chunk.hash,
                serde_json::to_string(&chunk.language)?,
                chunk.created_at.to_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn get_chunks_for_file(&self, file_path: &str) -> Result<Vec<CodeChunk>> {
        let pid = self.active_project()?;
        self.query_chunks("WHERE file_path=?1 AND project_id=?2", params![file_path, pid])
    }

    pub fn search_chunks_by_name(&self, query: &str) -> Result<Vec<CodeChunk>> {
        let pid = self.active_project()?;
        let pattern = format!("%{}%", query);
        self.query_chunks("WHERE name LIKE ?1 AND project_id=?2 LIMIT 20", params![pattern, pid])
    }

    pub fn get_all_chunks(&self) -> Result<Vec<CodeChunk>> {
        let pid = self.active_project()?;
        self.query_chunks("WHERE project_id=?1", params![pid])
    }

    fn query_chunks(&self, where_clause: &str, p: impl rusqlite::Params) -> Result<Vec<CodeChunk>> {
        let sql = format!(
            "SELECT id,project_id,file_path,chunk_type,name,content,start_line,end_line,hash,language,created_at
             FROM code_chunks {}", where_clause
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(p, |row| {
            Ok((
                row.get::<_,String>(0)?, row.get::<_,String>(1)?,
                row.get::<_,String>(2)?, row.get::<_,String>(3)?,
                row.get::<_,String>(4)?, row.get::<_,String>(5)?,
                row.get::<_,i64>(6)?,   row.get::<_,i64>(7)?,
                row.get::<_,String>(8)?, row.get::<_,String>(9)?,
                row.get::<_,String>(10)?,
            ))
        })?;
        Ok(rows.filter_map(|r| r.ok()).map(|(id,pid,fp,ct,name,content,sl,el,hash,lang,created)| {
            CodeChunk {
                id, project_id: pid, file_path: fp,
                chunk_type: serde_json::from_str(&ct).unwrap_or(ChunkType::Unknown),
                name, content,
                start_line: sl as usize, end_line: el as usize, hash,
                language: serde_json::from_str(&lang).unwrap_or(Language::Unknown),
                created_at: DateTime::parse_from_rfc3339(&created)
                    .map(|d| d.with_timezone(&Utc)).unwrap_or_else(|_| Utc::now()),
            }
        }).collect())
    }

    // ── GRAPH OPERATIONS ─────────────────────────────────────────

    pub fn upsert_graph_edge(
        &mut self,
        from_id: &str, from_name: &str,
        to_id: &str, to_name: &str,
        edge_type: &str, file_path: &str,
    ) -> Result<()> {
        let pid = self.active_project()?.to_string();
        let exists: bool = self.conn.query_row(
            "SELECT COUNT(*) FROM graph_edges
             WHERE from_chunk_id=?1 AND to_chunk_id=?2 AND edge_type=?3 AND project_id=?4",
            params![from_id, to_id, edge_type, pid],
            |r| r.get::<_,i64>(0),
        ).unwrap_or(0) > 0;
        if !exists {
            self.conn.execute(
                "INSERT INTO graph_edges
                 (project_id,from_chunk_id,from_chunk_name,to_chunk_id,to_chunk_name,edge_type,file_path)
                 VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![pid, from_id, from_name, to_id, to_name, edge_type, file_path],
            )?;
        }
        Ok(())
    }

    pub fn get_all_graph_edges(&self) -> Result<Vec<serde_json::Value>> {
        let pid = self.active_project()?;
        let mut stmt = self.conn.prepare(
            "SELECT from_chunk_id,from_chunk_name,to_chunk_id,to_chunk_name,edge_type,file_path
             FROM graph_edges WHERE project_id=?1"
        )?;
        let rows = stmt.query_map(params![pid], |row| {
            Ok(serde_json::json!({
                "from_chunk_id":   row.get::<_,String>(0)?,
                "from_chunk_name": row.get::<_,String>(1)?,
                "to_chunk_id":     row.get::<_,String>(2)?,
                "to_chunk_name":   row.get::<_,String>(3)?,
                "edge_type":       row.get::<_,String>(4)?,
                "file_path":       row.get::<_,String>(5)?,
            }))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn get_edges_for_chunk(&self, chunk_id: &str) -> Result<Vec<serde_json::Value>> {
        let pid = self.active_project()?;
        let mut stmt = self.conn.prepare(
            "SELECT from_chunk_id,from_chunk_name,to_chunk_id,to_chunk_name,edge_type,file_path
             FROM graph_edges WHERE (from_chunk_id=?1 OR to_chunk_id=?1) AND project_id=?2"
        )?;
        let rows = stmt.query_map(params![chunk_id, pid], |row| {
            Ok(serde_json::json!({
                "from_chunk_id":   row.get::<_,String>(0)?,
                "from_chunk_name": row.get::<_,String>(1)?,
                "to_chunk_id":     row.get::<_,String>(2)?,
                "to_chunk_name":   row.get::<_,String>(3)?,
                "edge_type":       row.get::<_,String>(4)?,
                "file_path":       row.get::<_,String>(5)?,
            }))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    // ── RUNTIME ERRORS ────────────────────────────────────────────

    pub fn store_runtime_error(&mut self, error: &RuntimeError) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO runtime_errors
             (id,project_id,raw_error,error_type,matched_chunk_id,matched_chunk_name,
              matched_file,matched_line,created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                error.id, error.project_id, error.raw_error, error.error_type,
                error.matched_chunk_id, error.matched_chunk_name,
                error.matched_file, error.matched_line.map(|l| l as i64),
                error.created_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn get_recent_errors(&self, limit: usize) -> Result<Vec<RuntimeError>> {
        let pid = self.active_project()?;
        let mut stmt = self.conn.prepare(
            "SELECT id,project_id,raw_error,error_type,matched_chunk_id,matched_chunk_name,
                    matched_file,matched_line,created_at
             FROM runtime_errors WHERE project_id=?1 ORDER BY created_at DESC LIMIT ?2"
        )?;
        let rows = stmt.query_map(params![pid, limit as i64], |row| {
            Ok(RuntimeError {
                id: row.get(0)?, project_id: row.get(1)?,
                raw_error: row.get(2)?, error_type: row.get(3)?,
                matched_chunk_id: row.get(4)?, matched_chunk_name: row.get(5)?,
                matched_file: row.get(6)?,
                matched_line: row.get::<_,Option<i64>>(7)?.map(|l| l as usize),
                created_at: {
                    let s: String = row.get(8)?;
                    DateTime::parse_from_rfc3339(&s).map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now())
                },
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    // ── SESSION OPERATIONS ────────────────────────────────────────

    pub fn create_session(&mut self, task: &str, agent_type: &str, context: &str) -> Result<String> {
        let pid = self.active_project()?.to_string();
        let session_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO agent_sessions
             (session_id,project_id,task_description,agent_type,status,context_snapshot,
              reasoning_log,progress_notes,created_at,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![session_id, pid, task, agent_type, "active", context, "[]", "", now, now],
        )?;
        Ok(session_id)
    }

    pub fn update_session_progress(&mut self, session_id: &str, notes: &str, log_entry: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let current: String = self.conn.query_row(
            "SELECT reasoning_log FROM agent_sessions WHERE session_id=?1",
            params![session_id], |r| r.get(0),
        ).unwrap_or_else(|_| "[]".to_string());
        let mut log: Vec<String> = serde_json::from_str(&current).unwrap_or_default();
        log.push(log_entry.to_string());
        self.conn.execute(
            "UPDATE agent_sessions SET progress_notes=?1,reasoning_log=?2,updated_at=?3,status='paused'
             WHERE session_id=?4",
            params![notes, serde_json::to_string(&log)?, now, session_id],
        )?;
        Ok(())
    }

    pub fn get_latest_paused_session(&self, agent_type: &str) -> Result<Option<AgentSession>> {
        let pid = self.active_project()?;
        let result = self.conn.query_row(
            "SELECT session_id,project_id,task_description,agent_type,status,context_snapshot,
                    reasoning_log,progress_notes,created_at,updated_at
             FROM agent_sessions WHERE agent_type=?1 AND status='paused' AND project_id=?2
             ORDER BY updated_at DESC LIMIT 1",
            params![agent_type, pid],
            |row| Ok((
                row.get::<_,String>(0)?, row.get::<_,String>(1)?,
                row.get::<_,String>(2)?, row.get::<_,String>(3)?,
                row.get::<_,String>(4)?, row.get::<_,String>(5)?,
                row.get::<_,String>(6)?, row.get::<_,String>(7)?,
                row.get::<_,String>(8)?, row.get::<_,String>(9)?,
            )),
        );
        match result {
            Ok((sid,pid,task,at,status,ctx,log,notes,created,updated)) => {
                Ok(Some(AgentSession {
                    session_id: sid, project_id: pid,
                    task_description: task, agent_type: at,
                    status: serde_json::from_str(&format!("\"{}\"",status))
                        .unwrap_or(SessionStatus::Paused),
                    context_snapshot: ctx,
                    reasoning_log: serde_json::from_str(&log).unwrap_or_default(),
                    progress_notes: notes,
                    created_at: DateTime::parse_from_rfc3339(&created)
                        .map(|d| d.with_timezone(&Utc)).unwrap_or_else(|_| Utc::now()),
                    updated_at: DateTime::parse_from_rfc3339(&updated)
                        .map(|d| d.with_timezone(&Utc)).unwrap_or_else(|_| Utc::now()),
                }))
            }
            Err(_) => Ok(None),
        }
    }

    // ── MEMORY LOG ────────────────────────────────────────────────

    pub fn log_memory(&mut self, entry_type: &str, content: &str, tags: &[&str]) -> Result<()> {
        let pid = self.active_project().unwrap_or("global").to_string();
        self.conn.execute(
            "INSERT INTO memory_log (project_id,entry_type,content,tags,created_at)
             VALUES (?1,?2,?3,?4,?5)",
            params![pid, entry_type, content, serde_json::to_string(tags)?, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    // ── STATS ─────────────────────────────────────────────────────

    pub fn get_stats(&self) -> Result<serde_json::Value> {
        let pid = self.active_project().ok();
        let project_count: i64 = self.conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0)).unwrap_or(0);
        let file_count: i64 = match pid {
            Some(p) => self.conn.query_row("SELECT COUNT(*) FROM project_files WHERE project_id=?1", params![p], |r| r.get(0)).unwrap_or(0),
            None    => self.conn.query_row("SELECT COUNT(*) FROM project_files", [], |r| r.get(0)).unwrap_or(0),
        };
        let chunk_count: i64 = match pid {
            Some(p) => self.conn.query_row("SELECT COUNT(*) FROM code_chunks WHERE project_id=?1", params![p], |r| r.get(0)).unwrap_or(0),
            None    => self.conn.query_row("SELECT COUNT(*) FROM code_chunks", [], |r| r.get(0)).unwrap_or(0),
        };
        let edge_count: i64 = match pid {
            Some(p) => self.conn.query_row("SELECT COUNT(*) FROM graph_edges WHERE project_id=?1", params![p], |r| r.get(0)).unwrap_or(0),
            None    => self.conn.query_row("SELECT COUNT(*) FROM graph_edges", [], |r| r.get(0)).unwrap_or(0),
        };
        let error_count: i64 = self.conn.query_row("SELECT COUNT(*) FROM runtime_errors", [], |r| r.get(0)).unwrap_or(0);
        Ok(serde_json::json!({
            "projects_tracked": project_count,
            "active_project":   pid,
            "files_indexed":    file_count,
            "chunks_stored":    chunk_count,
            "graph_edges":      edge_count,
            "runtime_errors_logged": error_count,
        }))
    }
}
