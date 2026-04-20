# core_client.py — Phase 4: embedding + diff + graph export methods
import httpx
import asyncio
import logging
from typing import Optional

logger = logging.getLogger("mvp.core_client")

class RustCoreClient:
    def __init__(self, base_url: str = "http://127.0.0.1:8080"):
        self.base_url = base_url
        self.client = httpx.AsyncClient(timeout=120.0)

    async def wait_for_core(self, retries: int = 10, delay: float = 2.0):
        for i in range(retries):
            try:
                r = await self.client.get(f"{self.base_url}/health")
                if r.status_code == 200:
                    logger.info("✅ Rust Core ready")
                    return
            except Exception:
                pass
            logger.info(f"Waiting for Rust Core... ({i+1}/{retries})")
            await asyncio.sleep(delay)
        raise RuntimeError("Rust Core did not start in time")

    async def scan(self, project_root: str) -> dict:
        r = await self.client.post(f"{self.base_url}/scan", json={"project_root": project_root})
        r.raise_for_status(); return r.json()

    async def get_chunks_for_file(self, file_path: str) -> list[dict]:
        r = await self.client.post(f"{self.base_url}/chunks/file", json={"file_path": file_path})
        r.raise_for_status(); return r.json()

    async def search_chunks(self, query: str) -> list[dict]:
        r = await self.client.post(f"{self.base_url}/chunks/search", json={"query": query})
        r.raise_for_status(); return r.json()

    async def create_session(self, task: str, agent_type: str, context: str) -> str:
        r = await self.client.post(f"{self.base_url}/session/create",
            json={"task_description": task, "agent_type": agent_type, "context_snapshot": context})
        r.raise_for_status(); return r.json()["session_id"]

    async def update_session(self, session_id: str, notes: str, log_entry: str):
        r = await self.client.post(f"{self.base_url}/session/update",
            json={"session_id": session_id, "progress_notes": notes, "log_entry": log_entry})
        r.raise_for_status()

    async def resume_session(self, agent_type: str) -> Optional[dict]:
        r = await self.client.post(f"{self.base_url}/session/resume", json={"agent_type": agent_type})
        r.raise_for_status(); return r.json()

    async def log_memory(self, entry_type: str, content: str, tags: list[str]):
        r = await self.client.post(f"{self.base_url}/memory/log",
            json={"entry_type": entry_type, "content": content, "tags": tags})
        r.raise_for_status()

    async def get_stats(self) -> dict:
        r = await self.client.get(f"{self.base_url}/stats")
        r.raise_for_status(); return r.json()

    async def list_projects(self) -> list[dict]:
        r = await self.client.get(f"{self.base_url}/projects")
        r.raise_for_status(); return r.json()

    async def switch_project(self, project_id: str) -> dict:
        r = await self.client.post(f"{self.base_url}/projects/switch", json={"project_id": project_id})
        r.raise_for_status(); return r.json()

    async def get_graph_all(self) -> dict:
        r = await self.client.get(f"{self.base_url}/graph/all")
        r.raise_for_status(); return r.json()

    # ── Phase 4: Embedding ────────────────────────────────────────

    async def store_embedding(self, chunk_id: str, project_id: str, embedding: list[float]):
        r = await self.client.post(f"{self.base_url}/chunks/embed",
            json={"chunk_id": chunk_id, "project_id": project_id, "embedding": embedding})
        r.raise_for_status()

    async def search_chunks_similar(self, embedding: list[float], top_k: int = 10) -> list[dict]:
        r = await self.client.post(f"{self.base_url}/chunks/similar",
            json={"embedding": embedding, "top_k": top_k})
        r.raise_for_status(); return r.json()

    # ── Phase 4: Diff ─────────────────────────────────────────────

    async def compute_diff(self, file_path: str, old_content: str, new_content: str) -> dict:
        r = await self.client.post(f"{self.base_url}/diff/compute",
            json={"file_path": file_path, "old_content": old_content, "new_content": new_content})
        r.raise_for_status(); return r.json()

    # ── Phase 4: Graph export ─────────────────────────────────────

    async def export_graph_dot(self) -> str:
        r = await self.client.get(f"{self.base_url}/graph/export/dot")
        r.raise_for_status(); return r.text

    async def export_graph_json(self) -> dict:
        r = await self.client.get(f"{self.base_url}/graph/export/json")
        r.raise_for_status(); return r.json()
