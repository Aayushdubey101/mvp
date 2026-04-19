# context/retriever.py
# Retrieves ONLY relevant context for a task (avoids token waste)
# Combines: Rust chunk search + ChromaDB memory retrieval
# Enforces a token budget before sending to LLM

import tiktoken
import logging
from typing import Optional

from core_client import RustCoreClient
from memory.chroma_store import ChromaMemoryStore

logger = logging.getLogger("mvp.context")

TOKEN_BUDGET = 6000  # max tokens to send as context to any agent

class ContextRetriever:
    def __init__(self, rust_client: RustCoreClient, memory_store: ChromaMemoryStore):
        self.rust_client = rust_client
        self.memory_store = memory_store
        self.tokenizer = tiktoken.get_encoding("cl100k_base")

    def _count_tokens(self, text: str) -> int:
        return len(self.tokenizer.encode(text))

    def _trim_to_budget(self, items: list[str], budget: int) -> list[str]:
        """Keep as many items as possible within token budget"""
        kept = []
        used = 0
        for item in items:
            tokens = self._count_tokens(item)
            if used + tokens > budget:
                break
            kept.append(item)
            used += tokens
        logger.debug(f"Context: {len(kept)}/{len(items)} items kept within {budget} token budget (used {used})")
        return kept

    async def get_context(self, task: str, prior_context: Optional[str] = None) -> dict:
        """
        Build a context package for the agent:
        - Relevant code chunks from Rust Core (structural)
        - Relevant memories from ChromaDB (semantic / historical)
        - Prior session context if resuming
        """
        context_parts = []

        # 1. Prior session context (A2A continuity) — highest priority
        if prior_context:
            context_parts.append(f"[RESUMED SESSION CONTEXT]\n{prior_context}")

        # 2. Semantic memory from past work
        memories = await self.memory_store.retrieve_relevant_chunks(task, top_k=5)
        for mem in memories:
            context_parts.append(f"[PAST MEMORY]\n{mem}")

        # 3. Structural code chunks from Rust Core
        chunks = await self.rust_client.search_chunks(task)
        for chunk in chunks[:10]:  # top 10 by name match
            chunk_text = (
                f"[CODE CHUNK] {chunk.get('name')} in {chunk.get('file_path')} "
                f"(lines {chunk.get('start_line')}-{chunk.get('end_line')})\n"
                f"{chunk.get('content', '')}"
            )
            context_parts.append(chunk_text)

        # 4. Trim to token budget
        trimmed = self._trim_to_budget(context_parts, TOKEN_BUDGET)

        return {
            "task": task,
            "chunks_retrieved": len([p for p in trimmed if "[CODE CHUNK]" in p]),
            "memories_retrieved": len([p for p in trimmed if "[PAST MEMORY]" in p]),
            "context_text": "\n\n---\n\n".join(trimmed),
            "token_estimate": sum(self._count_tokens(p) for p in trimmed),
        }
