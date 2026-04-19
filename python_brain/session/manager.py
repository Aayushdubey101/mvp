# session/manager.py
# A2A Session continuity manager
# If an agent stops mid-task, the next agent resumes from the saved state

import logging
from core_client import RustCoreClient

logger = logging.getLogger("mvp.session")

class SessionManager:
    def __init__(self, rust_client: RustCoreClient):
        self.rust_client = rust_client

    async def create(self, task: str, agent_type: str, context: str) -> str:
        session_id = await self.rust_client.create_session(task, agent_type, context)
        logger.info(f"New session: {session_id} ({agent_type})")
        return session_id

    async def checkpoint(self, session_id: str, notes: str, log: str):
        """Save progress so the next agent can resume"""
        await self.rust_client.update_session(session_id, notes, log)
        logger.info(f"Session checkpointed: {session_id}")

    async def get_resumable(self, agent_type: str) -> dict | None:
        """Get the most recent paused session for this agent type"""
        return await self.rust_client.resume_session(agent_type)

    async def get(self, session_id: str) -> dict:
        # For now, use resume endpoint — extend later for direct session lookup
        return {"session_id": session_id, "note": "direct session lookup coming in Phase 2"}
