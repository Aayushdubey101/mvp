# python_brain/main.py — Phase 4
from fastapi import FastAPI, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import PlainTextResponse
from contextlib import asynccontextmanager
from pydantic import BaseModel
import uvicorn, logging

from agents.orchestrator import AgentOrchestrator
from memory.chroma_store import ChromaMemoryStore
from session.manager import SessionManager
from context.retriever import ContextRetriever
from guardian.agent import GuardianAgent
from embedding.indexer import EmbeddingIndexer
from core_client import RustCoreClient

logging.basicConfig(level=logging.INFO)
logger = logging.getLogger("mvp.brain")

rust_client: RustCoreClient = None
memory_store: ChromaMemoryStore = None
session_manager: SessionManager = None
context_retriever: ContextRetriever = None
guardian: GuardianAgent = None
orchestrator: AgentOrchestrator = None
embedding_indexer: EmbeddingIndexer = None

@asynccontextmanager
async def lifespan(app: FastAPI):
    global rust_client, memory_store, session_manager, context_retriever
    global guardian, orchestrator, embedding_indexer

    logger.info("🧠 MVP Python Brain v0.4.0 starting...")
    rust_client       = RustCoreClient(base_url="http://127.0.0.1:8080")
    await rust_client.wait_for_core()

    memory_store      = ChromaMemoryStore()
    session_manager   = SessionManager(rust_client=rust_client)
    context_retriever = ContextRetriever(rust_client=rust_client, memory_store=memory_store)
    guardian          = GuardianAgent()
    embedding_indexer = EmbeddingIndexer(rust_client=rust_client)
    orchestrator      = AgentOrchestrator(
        rust_client=rust_client, memory_store=memory_store,
        session_manager=session_manager, context_retriever=context_retriever,
        guardian=guardian,
    )
    logger.info("✅ All systems ready (Phase 4: embeddings + parallel agents + diff-aware Guardian)")
    yield
    logger.info("🛑 Shutting down")

app = FastAPI(title="MVP Intelligence Layer", version="0.4.0", lifespan=lifespan)
app.add_middleware(CORSMiddleware, allow_origins=["*"], allow_methods=["*"], allow_headers=["*"])

# ── Models ────────────────────────────────────────────────────────

class ScanRequest(BaseModel):
    project_root: str
    auto_embed: bool = True   # Phase 4: auto-index embeddings after scan

class TaskRequest(BaseModel):
    task: str
    agent_type: str = "coder"   # coder | debugger | refactor | security | parallel
    session_id: str | None = None
    old_content: str | None = None   # Phase 4: for diff-aware Guardian
    file_path: str | None = None

class TaskResponse(BaseModel):
    session_id: str
    result: str
    validated: bool
    guardian_notes: str
    warnings: list[str]
    retries_used: int = 0
    parallel_results: dict | None = None

class SwitchProjectRequest(BaseModel):
    project_id: str

# ── Endpoints ─────────────────────────────────────────────────────

@app.get("/health")
async def health():
    return {"status": "ok", "service": "MVP Python Brain", "version": "0.4.0"}

@app.post("/project/scan")
async def scan_project(req: ScanRequest):
    result = await rust_client.scan(req.project_root)
    logger.info(f"Scan: {result}")

    # Phase 4: auto-index embeddings after scan
    if req.auto_embed:
        project_id = result.get("project_id", "")
        if project_id:
            embed_count = await embedding_indexer.index_project(project_id)
            result["embeddings_indexed"] = embed_count

    return result

@app.post("/project/embed")
async def embed_project(req: SwitchProjectRequest):
    """Manually trigger embedding indexing for a project."""
    count = await embedding_indexer.index_project(req.project_id)
    return {"project_id": req.project_id, "embeddings_indexed": count}

@app.post("/task", response_model=TaskResponse)
async def run_task(req: TaskRequest):
    try:
        # Pass diff-awareness to orchestrator → Guardian
        # Guardian.validate() signature updated in Phase 4 to accept old_content
        result = await orchestrator.run(
            task=req.task,
            agent_type=req.agent_type,
            session_id=req.session_id,
        )
        # If diff info provided, re-run Guardian in diff-aware mode
        if req.old_content and req.file_path and result.get("result"):
            verdict = await guardian.validate(
                task=req.task,
                agent_type=req.agent_type,
                context_used="",
                agent_output=result["result"],
                old_content=req.old_content,
                file_path=req.file_path,
                rust_client=rust_client,
            )
            result["validated"]      = verdict.is_valid
            result["guardian_notes"] = verdict.reasoning
            result["warnings"]       = verdict.warnings
        return result
    except Exception as e:
        logger.error(f"Task failed: {e}")
        raise HTTPException(status_code=500, detail=str(e))

@app.get("/stats")
async def stats():
    return await rust_client.get_stats()

@app.get("/session/{session_id}")
async def get_session(session_id: str):
    return await session_manager.get(session_id)

@app.get("/projects")
async def list_projects():
    return await rust_client.list_projects()

@app.post("/projects/switch")
async def switch_project(req: SwitchProjectRequest):
    return await rust_client.switch_project(req.project_id)

@app.get("/graph/export/dot", response_class=PlainTextResponse)
async def export_graph_dot():
    return await rust_client.export_graph_dot()

@app.get("/graph/export/json")
async def export_graph_json():
    return await rust_client.export_graph_json()

if __name__ == "__main__":
    uvicorn.run("main:app", host="127.0.0.1", port=8000, reload=True)
