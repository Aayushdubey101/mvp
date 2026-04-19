# python_brain/main.py — Phase 3
from fastapi import FastAPI, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from contextlib import asynccontextmanager
from pydantic import BaseModel
import uvicorn
import logging

from agents.orchestrator import AgentOrchestrator
from memory.chroma_store import ChromaMemoryStore
from session.manager import SessionManager
from context.retriever import ContextRetriever
from guardian.agent import GuardianAgent
from core_client import RustCoreClient

logging.basicConfig(level=logging.INFO)
logger = logging.getLogger("mvp.brain")

rust_client: RustCoreClient = None
memory_store: ChromaMemoryStore = None
session_manager: SessionManager = None
context_retriever: ContextRetriever = None
guardian: GuardianAgent = None
orchestrator: AgentOrchestrator = None

@asynccontextmanager
async def lifespan(app: FastAPI):
    global rust_client, memory_store, session_manager, context_retriever, guardian, orchestrator
    logger.info("🧠 MVP Python Brain v0.3.0 starting...")

    rust_client      = RustCoreClient(base_url="http://127.0.0.1:8080")
    await rust_client.wait_for_core()

    memory_store     = ChromaMemoryStore()
    session_manager  = SessionManager(rust_client=rust_client)
    context_retriever= ContextRetriever(rust_client=rust_client, memory_store=memory_store)
    guardian         = GuardianAgent()
    orchestrator     = AgentOrchestrator(
        rust_client=rust_client, memory_store=memory_store,
        session_manager=session_manager, context_retriever=context_retriever,
        guardian=guardian,
    )
    logger.info("✅ All systems initialized (LangGraph orchestrator active)")
    yield
    logger.info("🛑 Python Brain shutting down")

app = FastAPI(
    title="MVP Intelligence Layer",
    description="Python Brain v0.3.0 — LangGraph orchestrator, multi-project, self-healing Guardian",
    version="0.3.0",
    lifespan=lifespan,
)
app.add_middleware(CORSMiddleware, allow_origins=["*"], allow_methods=["*"], allow_headers=["*"])

# ── Models ────────────────────────────────────────────────────────

class ScanRequest(BaseModel):
    project_root: str

class TaskRequest(BaseModel):
    task: str
    agent_type: str = "coder"
    session_id: str | None = None

class TaskResponse(BaseModel):
    session_id: str
    result: str
    validated: bool
    guardian_notes: str
    warnings: list[str]
    retries_used: int = 0  # Phase 3: self-heal counter

class SwitchProjectRequest(BaseModel):
    project_id: str

# ── Endpoints ─────────────────────────────────────────────────────

@app.get("/health")
async def health():
    return {"status": "ok", "service": "MVP Python Brain", "version": "0.3.0"}

@app.post("/project/scan")
async def scan_project(req: ScanRequest):
    result = await rust_client.scan(req.project_root)
    logger.info(f"Scan: {result}")
    return result

@app.post("/task", response_model=TaskResponse)
async def run_task(req: TaskRequest):
    try:
        return await orchestrator.run(
            task=req.task, agent_type=req.agent_type, session_id=req.session_id,
        )
    except Exception as e:
        logger.error(f"Task failed: {e}")
        raise HTTPException(status_code=500, detail=str(e))

@app.get("/stats")
async def stats():
    return await rust_client.get_stats()

@app.get("/session/{session_id}")
async def get_session(session_id: str):
    return await session_manager.get(session_id)

# Phase 3: project management
@app.get("/projects")
async def list_projects():
    return await rust_client.list_projects()

@app.post("/projects/switch")
async def switch_project(req: SwitchProjectRequest):
    return await rust_client.switch_project(req.project_id)

if __name__ == "__main__":
    uvicorn.run("main:app", host="127.0.0.1", port=8000, reload=True)
