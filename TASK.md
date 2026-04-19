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

## CURRENT STATUS: PHASE 3 COMPLETE ✅

### RUST CORE — C:\claude_work\mvp\rust_core\
| File | Status | What changed in Phase 3 |
|------|--------|--------------------------|
| Cargo.toml | ✅ v0.3.0 | No new deps (regex+clap from P2 sufficient) |
| src/main.rs | ✅ | Unchanged |
| src/state/mod.rs | ✅ | Full multi-project: project_id on ALL tables, register_project(), list_projects(), set_active_project(), ProjectRecord |
| src/scanner/mod.rs | ✅ | Takes project_id parameter, scopes files per project |
| src/chunker/mod.rs | ✅ | Takes project_id, passes it to all chunks |
| src/graph/mod.rs | ✅ | **Tree-sitter AST CallAnalyzer** — walks call_expression/call nodes in Rust/Python/JS/TS ASTs, replaces text-pattern matching |
| src/api/mod.rs | ✅ | Added /projects (GET), /projects/switch (POST), scan now returns project_id |
| src/error_linker/mod.rs | ✅ | project_id aware |

### PYTHON BRAIN — C:\claude_work\mvp\python_brain\
| File | Status | What changed in Phase 3 |
|------|--------|--------------------------|
| pyproject.toml | ✅ v0.3.0 | Version bump |
| main.py | ✅ | TaskResponse has retries_used, /projects endpoints |
| core_client.py | ✅ | Added list_projects(), switch_project() |
| cli.py | ✅ | Added `mvp project list/switch`, retries display |
| agents/orchestrator.py | ✅ | **LangGraph StateGraph** — 6 nodes: retrieve_context → create_session → execute_agent → validate → (self_heal loop) → store_memory |
| agents/security.py | ✅ | Unchanged |
| guardian/agent.py | ✅ | Unchanged |
| All other files | ✅ | Unchanged |

### DASHBOARD — C:\claude_work\mvp\dashboard\
| File | Status | Purpose |
|------|--------|---------|
| index.html | ✅ NEW | Full React-less D3 dashboard — graph viz, task runner, error feed, chunk inspector, project switcher |

---

## HOW TO RUN

### Terminal 1 — Rust Core
```bash
cd C:\claude_work\mvp\rust_core
cargo run
# API on http://127.0.0.1:8080
```

### Terminal 2 — Python Brain
```bash
cd C:\claude_work\mvp\python_brain
cp .env.example .env    # add GOOGLE_API_KEY
uv venv && uv sync
uv run python main.py
# API on http://127.0.0.1:8000
```

### Dashboard
```bash
# Open in browser (no server needed — plain HTML)
start C:\claude_work\mvp\dashboard\index.html
```

### CLI
```bash
uv run python cli.py scan C:/myproject
uv run python cli.py task "Add error handling to login" --agent coder
uv run python cli.py project list
uv run python cli.py project switch <project_id>
uv run python cli.py graph build
uv run python cli.py graph show
uv run python cli.py error submit "panic at src/main.rs:42"
uv run python cli.py stats
```

---

## LANGGRAPH FLOW (Phase 3 Orchestrator)

```
retrieve_context
      │
create_session
      │
execute_agent ◄──────────────────────────────┐
      │                                       │
   validate                                   │
      │                                       │
   ┌──┴──────────────────────────┐            │
   │                             │            │
 valid              invalid + retries < 2     │
   │                             │            │
store_memory              self_heal ──────────┘
   │                     (enriches prompt with
  END               Guardian's issues + correction)
```

After MAX_RETRIES=2 exhausted, accepts best available output and stores.

---

## KEY DESIGN DECISIONS (Do Not Change)
1. Gemini 1.5 Flash for all LLM calls — one key, free tier
2. ChromaDB local — no cloud, no key
3. SQLite in Rust — persistent brain, multi-project scoped
4. Guardian ALWAYS runs — zero bypass
5. Hash dedup — unchanged files/chunks never reprocessed
6. 6000 token budget in ContextRetriever
7. uv for Python package management
8. AST call detection via tree-sitter (Phase 3 upgrade from text patterns)
9. LangGraph state machine for orchestration (Phase 3)
10. Self-healing: MAX_RETRIES=2, Guardian issues fed back into next prompt

---

## PHASE 4 IDEAS (future)
1. VSCode extension — show chunk edges inline, run tasks from editor
2. Embedding-based chunk search (replace LIKE query with cosine similarity in Rust)
3. LangGraph multi-agent parallelism — run coder + security simultaneously
4. Diff-aware Guardian — only validate changed lines, not whole file
5. Export graph as JSON/DOT for external visualization tools
