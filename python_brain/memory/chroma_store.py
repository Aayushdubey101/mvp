# memory/chroma_store.py — Phase 5: weighted retrieval
# Recent validated outputs are weighted higher in similarity search
# Uses metadata timestamp scoring to boost newer memories

import chromadb
from chromadb.utils.embedding_functions import SentenceTransformerEmbeddingFunction
from datetime import datetime, timezone
import logging
import uuid
import math

logger = logging.getLogger("mvp.memory")

RECENCY_HALF_LIFE_DAYS = 7.0   # memories older than 7 days score 50% as high


def _recency_weight(created_at_iso: str) -> float:
    """Exponential decay weight — recent memories score closer to 1.0."""
    try:
        created = datetime.fromisoformat(created_at_iso.replace("Z", "+00:00"))
        now = datetime.now(timezone.utc)
        age_days = (now - created).total_seconds() / 86400.0
        return math.exp(-math.log(2) * age_days / RECENCY_HALF_LIFE_DAYS)
    except Exception:
        return 0.5


class ChromaMemoryStore:
    def __init__(self, persist_dir: str = "./chroma_db"):
        self.client = chromadb.PersistentClient(path=persist_dir)
        self.embed_fn = SentenceTransformerEmbeddingFunction(
            model_name="all-MiniLM-L6-v2"
        )
        self.collection = self.client.get_or_create_collection(
            name="mvp_memory",
            embedding_function=self.embed_fn,
            metadata={"hnsw:space": "cosine"},
        )
        logger.info(f"ChromaDB: {self.collection.count()} existing memories")

    async def store(self, content: str, metadata: dict) -> str:
        doc_id = str(uuid.uuid4())
        # Always store ISO timestamp so recency weighting works
        metadata.setdefault("created_at", datetime.now(timezone.utc).isoformat())
        self.collection.add(
            documents=[content],
            metadatas=[metadata],
            ids=[doc_id],
        )
        logger.debug(f"Memory stored: {doc_id}")
        return doc_id

    async def retrieve(self, query: str, n_results: int = 5) -> list[dict]:
        count = self.collection.count()
        if count == 0:
            return []
        results = self.collection.query(
            query_texts=[query],
            n_results=min(n_results * 2, count),   # fetch 2x, then re-rank with recency
            include=["documents", "metadatas", "distances"],
        )
        memories = []
        for i, doc in enumerate(results["documents"][0]):
            meta = results["metadatas"][0][i]
            distance = results["distances"][0][i]
            cosine_sim = 1.0 - distance

            # Phase 5: recency-weighted score
            recency = _recency_weight(meta.get("created_at", ""))
            weighted_score = cosine_sim * (0.7 + 0.3 * recency)

            memories.append({
                "content": doc,
                "metadata": meta,
                "distance": distance,
                "cosine_sim": cosine_sim,
                "recency_weight": recency,
                "weighted_score": weighted_score,
            })

        # Re-rank by weighted score
        memories.sort(key=lambda m: m["weighted_score"], reverse=True)
        return memories[:n_results]

    async def retrieve_relevant_chunks(self, task: str, top_k: int = 5) -> list[str]:
        """Return content strings of the top-k relevant memories."""
        memories = await self.retrieve(task, n_results=top_k)
        # Only return memories with reasonable similarity (cosine > 0.3)
        return [m["content"] for m in memories if m["cosine_sim"] > 0.3]

    async def get_collection_stats(self) -> dict:
        count = self.collection.count()
        return {"total_memories": count, "recency_half_life_days": RECENCY_HALF_LIFE_DAYS}
