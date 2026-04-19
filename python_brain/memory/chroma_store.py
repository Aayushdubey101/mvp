# memory/chroma_store.py
# Vector memory using ChromaDB
# Stores validated outputs, past decisions, and code summaries
# Python agents query this for semantic similarity

import chromadb
from chromadb.utils.embedding_functions import SentenceTransformerEmbeddingFunction
import logging
import uuid

logger = logging.getLogger("mvp.memory")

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
        logger.info(f"ChromaDB initialized: {self.collection.count()} existing memories")

    async def store(self, content: str, metadata: dict) -> str:
        doc_id = str(uuid.uuid4())
        self.collection.add(
            documents=[content],
            metadatas=[metadata],
            ids=[doc_id],
        )
        logger.debug(f"Memory stored: {doc_id}")
        return doc_id

    async def retrieve(self, query: str, n_results: int = 5) -> list[dict]:
        results = self.collection.query(
            query_texts=[query],
            n_results=min(n_results, self.collection.count() or 1),
        )
        memories = []
        for i, doc in enumerate(results["documents"][0]):
            memories.append({
                "content": doc,
                "metadata": results["metadatas"][0][i],
                "distance": results["distances"][0][i],
            })
        return memories

    async def retrieve_relevant_chunks(self, task: str, top_k: int = 8) -> list[str]:
        memories = await self.retrieve(task, n_results=top_k)
        return [m["content"] for m in memories if m["distance"] < 0.7]
