# context/retriever.py — Phase 4
# Now uses embedding-based cosine similarity search (via /chunks/similar)
# Falls back to LIKE-based name search if no embeddings indexed yet
# Token budget enforcement unchanged

import tiktoken
import logging
from typing import Optional

from core_client import RustCoreClient
from memory.chroma_store import ChromaMemoryStore

logger = logging.getLogger("mvp.context")

TOKEN_BUDGET = 6000

class ContextRetriever:
    def __init__(self, rust_client: RustCoreClient, memory_store: ChromaMemoryStore):
        self.rust_client = rust_client
        self.memory_store = memory_store
        self.tokenizer = tiktoken.get_encoding("cl100k_base")
        self._embedder = None  # lazy import to avoid circular deps

    def _count_tokens(self, text: str) -> int:
        return len(self.tokenizer.encode(text))

    def _trim_to_budget(self, items: list[str], budget: int) -> list[str]:
        kept, used = [], 0
        for item in items:
            t = self._count_tokens(item)
            if used + t > budget:
                break
            kept.append(item)
            used += t
        logger.debug(f"Context: {len(kept)}/{len(items)} items, {used} tokens used")
        return kept

    async def _get_embedder(self):
        """Lazy-load the embedding indexer to avoid circular import."""
        if self._embedder is None:
            from embedding.indexer import EmbeddingIndexer
            self._embedder = EmbeddingIndexer(self.rust_client)
        return self._embedder

    async def _search_chunks_semantic(self, task: str, top_k: int = 10) -> list[dict]:
        """
        Phase 4: embedding-based search.
        Falls back to LIKE search if embedding table is empty or errors.
        """
        try:
            embedder = await self._get_embedder()
            query_embedding = await embedder.embed_query(task)
            results = await self.rust_client.search_chunks_similar(query_embedding, top_k)
            if results:
                logger.debug(f"Semantic search: {len(results)} results (top sim={results[0].get('similarity',0):.3f})")
                return results
        except Exception as e:
            logger.debug(f"Semantic search unavailable: {e}, falling back to name search")

        # Fallback: LIKE-based name search
        return await self.rust_client.search_chunks(task)

    async def get_context(self, task: str, prior_context: Optional[str] = None) -> dict:
        context_parts = []

        # 1. Prior session context — highest priority
        if prior_context:
            context_parts.append(f"[RESUMED SESSION CONTEXT]\n{prior_context}")

        # 2. Semantic memory from ChromaDB
        memories = await self.memory_store.retrieve_relevant_chunks(task, top_k=5)
        for mem in memories:
            context_parts.append(f"[PAST MEMORY]\n{mem}")

        # 3. Phase 4: embedding-based chunk search (or LIKE fallback)
        chunks = await self._search_chunks_semantic(task, top_k=10)
        for chunk in chunks:
            # Handle both embedding search result schema and LIKE search schema
            name      = chunk.get("chunk_name") or chunk.get("name", "?")
            file_path = chunk.get("file_path", "?")
            sl        = chunk.get("start_line", 0)
            el        = chunk.get("end_line", 0)
            content   = chunk.get("content", "")
            sim       = chunk.get("similarity")
            sim_tag   = f" [sim={sim:.3f}]" if sim is not None else ""

            chunk_text = (
                f"[CODE CHUNK]{sim_tag} {name} in {file_path} (lines {sl}-{el})\n{content}"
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
