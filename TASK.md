# MVP — TASK.md (AI Handover Document)
# Read this FIRST in every new session before touching any code.

---

## SYSTEM NAME
MVP — Multi-Agent Project Intelligence SDK

## PROJECT PATH
C:\claude_work\mvp\

## API KEYS — ONLY ONE
| Key | Purpose | Location |
|-----|---------|----------|
| GOOGLE_API_KEY | All agents + Guardian (Gemini 1.5 Flash) | python_brain/.env |

NO Groq. NO Zep. NO other external APIs. Everything else is local.

## PACKAGE MANAGER
Python: uv

```bash
cd C:\claude_work\mvp\python_brain
uv venv && uv sync
uv run python main.py
uv run python cli.py --help
```

---

## CURRENT STATUS: PHASE 4 COMPLETE ✅

### RUST CORE — C:\claude_work\mvp\rust_core\
| File | Status | Phase |
|------|--------|-------|
| Cargo.toml | ✅ v0.4.0 | P4: added `similar = "2"` |
| src/main.rs | ✅ | P4: declares embedding + diff modules |
| src/state/mod.rs | ✅ | P4: embedding schema, store_chunk_embedding(), search_chunks_similar(), embedding_count() in stats |
| src/scanner/mod.rs | ✅ | P3 |
| src/chunker/mod.rs | ✅ | P3 |
| src/graph/mod.rs | ✅ | P3: tree-sitter AST CallAnalyzer |
| src/api/mod.rs | ✅ | P4: POST /chunks/embed, POST /chunks/similar, POST /diff/compute, GET /graph/export/dot, GET /graph/export/json |
| src/watcher/mod.rs | ✅ | P1 |
| src/error_linker/mod.rs | ✅ | P3 |
| src/embedding/mod.rs | ✅ NEW P4 | Cosine similarity, SQLite BLOB storage, floats_to_bytes/bytes_to_floats |
| src/diff/mod.rs | ✅ NEW P4 | compute_diff() via `similar` crate, graph_to_dot() DOT exporter |

### PYTHON BRAIN — C:\claude_work\mvp\python_brain\
| File | Status | Phase |
|------|--------|-------|
| pyproject.toml | ✅ v0.4.0 | P4 |
| main.py | ✅ | P4: auto_embed, /project/embed, old_content diff-aware Guardian |
| core_client.py | ✅ | P4: store_embedding(), search_chunks_similar(), compute_diff(), export_graph_dot/json(), get_graph_all() |
| cli.py | ✅ | P4: embed cmd, --no-embed flag, --old-file diff flag, graph export, diff cmd, parallel agent |
| agents/orchestrator.py | ✅ | P4: agent_type="parallel" runs CoderAgent+SecurityAgent via asyncio.gather() |
| agents/coder.py | ✅ | P1 |
| agents/debugger.py | ✅ | P2 |
| agents/refactor.py | ✅ | P2 |
| agents/security.py | ✅ | P2 |
| guardian/agent.py | ✅ | P4: diff-aware validation (diff_chain + full_chain), skips if 0 lines changed |
| memory/chroma_store.py | ✅ | P1 |
| context/retriever.py | ✅ | P4: tries /chunks/similar first, falls back to LIKE |
| session/manager.py | ✅ | P2 |
| embedding/indexer.py | ✅ NEW P4 | EmbeddingIndexer: lazy model load, batch index_project(), embed_query() |
| embedding/__init__.py | ✅ NEW P4 | |

### DASHBOARD — C:\claude_work\mvp\dashboard\
| File | Status | Purpose |
|------|--------|---------|
| index.html | ✅ P3 | D3 force graph, task runner, project switcher, error feed, chunk inspector |

### VSCODE EXTENSION — C:\claude_work\mvp\vscode_extension\
| File | Status | Purpose |
|------|--------|---------|
| package.json | ✅ NEW P4 | Extension manifest, commands, keybindings |
| extension.js | ✅ NEW P4 | Main entry — registers all commands |
| src/mvpClient.js | ✅ NEW P4 | HTTP client to Brain (:8000) and Core (:8080) |
| src/taskPanel.js | ✅ NEW P4 | Webview panel — task runner UI inside VSCode |
| src/graphPanel.js | ✅ NEW P4 | Webview panel — D3 graph inside VSCode |
| src/chunkDecorator.js | ✅ NEW P4 | Inline decorations — highlights chunks and shows call edges |
| src/statusBar.js | ✅ NEW P4 | Status bar item showing active project + Brain status |
| README.md | ✅ NEW P4 | Install + usage instructions |

---

## HOW TO RUN

### Terminal 1 — Rust Core
```bash
cd C:\claude_work\mvp\rust_core
cargo run
```

### Terminal 2 — Python Brain
```bash
cd C:\claude_work\mvp\python_brain
cp .env.example .env    # add GOOGLE_API_KEY
uv venv && uv sync
uv run python main.py
```

### Dashboard
```bash
start C:\claude_work\mvp\dashboard\index.html
```

### CLI (full reference)
```bash
uv run python cli.py scan C:/myproject            # scan + auto-embed
uv run python cli.py scan C:/myproject --no-embed # scan without embedding
uv run python cli.py embed <project_id>           # embed manually
uv run python cli.py task "fix login bug" --agent coder
uv run python cli.py task "review code" --agent parallel  # coder+security simultaneously
uv run python cli.py task "refactor auth" --agent refactor --old-file auth.py
uv run python cli.py graph build
uv run python cli.py graph show
uv run python cli.py graph export --format dot --output graph.dot
uv run python cli.py graph export --format json --output graph.json
uv run python cli.py diff old.py new.py
uv run python cli.py project list
uv run python cli.py project switch <id>
uv run python cli.py error submit "panic at src/main.rs:42"
uv run python cli.py error recent
uv run python cli.py stats
```

### VSCode Extension
```bash
cd C:\claude_work\mvp\vscode_extension
npm install
# Press F5 in VSCode to launch Extension Development Host
# OR: package with vsce
npm install -g @vscode/vsce
vsce package          # produces mvp-*.vsix
code --install-extension mvp-*.vsix
```

---

## FULL ARCHITECTURE (Phase 4)

```
┌─────────────────────────────────────────────────────────────┐
│  User Interfaces                                            │
│  CLI (cli.py)  ·  Dashboard (index.html)  ·  VSCode Ext    │
└───────────────────────┬─────────────────────────────────────┘
                        │ HTTP
┌───────────────────────▼─────────────────────────────────────┐
│  Python Brain (FastAPI :8000)                               │
│  LangGraph orchestrator                                     │
│  ┌──────────────────────────────────────────────────────┐   │
│  │ retrieve_context → create_session → execute_agent    │   │
│  │   ↑ self_heal loop      ↓                            │   │
│  │               validate (Guardian)                    │   │
│  │                   ↓                                  │   │
│  │              store_memory → END                      │   │
│  └──────────────────────────────────────────────────────┘   │
│  Parallel mode: CoderAgent + SecurityAgent via gather()     │
│  Diff-aware Guardian: /diff/compute → validate delta only   │
│  Embeddings: sentence-transformers → /chunks/embed          │
│  Context: /chunks/similar (cosine) → fallback LIKE         │
└───────────────────────┬─────────────────────────────────────┘
                        │ HTTP
┌───────────────────────▼─────────────────────────────────────┐
│  Rust Core (Axum :8080)                                     │
│  SQLite ProjectBrain (multi-project, per project_id)        │
│  AST chunker (tree-sitter)                                  │
│  Call graph (petgraph + tree-sitter call_expression)        │
│  Embedding storage (BLOB cosine search)                     │
│  Diff engine (similar crate)                                │
│  Graph export (DOT + JSON)                                  │
│  File watcher (notify)                                      │
│  Error linker (regex → chunk by file+line)                  │
└─────────────────────────────────────────────────────────────┘
```

---

## KEY DESIGN DECISIONS (Do Not Change)
1. Gemini 1.5 Flash for all LLM calls — one key, free tier
2. ChromaDB local — no cloud, no key
3. SQLite in Rust — persistent brain, multi-project scoped
4. Guardian ALWAYS runs — zero bypass
5. Hash dedup — unchanged files/chunks never reprocessed
6. 6000 token budget in ContextRetriever
7. uv for Python package management
8. AST call detection via tree-sitter (P3)
9. LangGraph state machine for orchestration (P3)
10. Self-healing: MAX_RETRIES=2, Guardian issues fed back into next prompt (P3)
11. Embedding-based semantic search with cosine similarity in Rust (P4)
12. Parallel agents via asyncio.gather() — no blocking (P4)
13. Diff-aware Guardian validates delta only, skips if unchanged (P4)

---

## PHASE 5 IDEAS (future)
1. Streaming responses — SSE from Brain to dashboard/CLI for live agent output
2. Agent memory fine-tuning — weight recent validated outputs higher in ChromaDB retrieval
3. GitHub integration — auto-scan on git pull, link errors to commits
4. Test generation agent — AgentType="tester" generates pytest/cargo test from chunk
5. Benchmark suite — measure Guardian accuracy, self-heal rate, context retrieval precision
