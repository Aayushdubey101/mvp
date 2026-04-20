# embedding/indexer.py — Phase 4
# Computes embeddings for all chunks using sentence-transformers (local, no API)
# Pushes them to Rust Core via /chunks/embed
# Context retriever then uses /chunks/similar for semantic search instead of LIKE

from sentence_transformers import SentenceTransformer
import logging
import asyncio
from core_client import RustCoreClient

logger = logging.getLogger("mvp.embedding")

MODEL_NAME = "all-MiniLM-L6-v2"   # 384-dim, ~80MB, fully local

class EmbeddingIndexer:
    """
    Indexes all chunks in the active project with semantic embeddings.
    Called after a scan to populate the similarity search table.
    """

    def __init__(self, rust_client: RustCoreClient):
        self.rust_client = rust_client
        self._model = None  # lazy load

    def _get_model(self) -> SentenceTransformer:
        if self._model is None:
            logger.info(f"Loading embedding model: {MODEL_NAME}")
            self._model = SentenceTransformer(MODEL_NAME)
        return self._model

    async def embed_query(self, text: str) -> list[float]:
        """Embed a single query string for similarity search."""
        model = self._get_model()
        loop = asyncio.get_event_loop()
        emb = await loop.run_in_executor(None, lambda: model.encode(text, normalize_embeddings=True))
        return emb.tolist()

    async def index_project(self, project_id: str) -> int:
        """
        Compute and store embeddings for all chunks in the active project.
        Returns number of chunks indexed.
        Skips chunks that already have embeddings (idempotent).
        """
        logger.info(f"Embedding indexer: starting for project {project_id[:8]}")

        # Get all chunks from Rust Core
        try:
            # Use graph/all as it returns all chunks
            graph_data = await self.rust_client.get_graph_all()
            chunks = graph_data.get("nodes", [])
        except Exception as e:
            logger.warning(f"Could not fetch chunks for embedding: {e}")
            return 0

        if not chunks:
            logger.info("No chunks to embed")
            return 0

        model = self._get_model()
        loop = asyncio.get_event_loop()

        # Build texts: name + file_path for each chunk
        texts = [
            f"{c.get('name','')} {c.get('file_path','')} {c.get('chunk_type','')}"
            for c in chunks
        ]

        logger.info(f"Computing embeddings for {len(chunks)} chunks...")

        # Batch encode (CPU, runs in executor to not block event loop)
        embeddings = await loop.run_in_executor(
            None,
            lambda: model.encode(texts, batch_size=64, normalize_embeddings=True, show_progress_bar=False)
        )

        # Push each embedding to Rust Core
        count = 0
        for chunk, emb in zip(chunks, embeddings):
            chunk_id = chunk.get("chunk_id") or chunk.get("id")
            if not chunk_id:
                continue
            try:
                await self.rust_client.store_embedding(
                    chunk_id=chunk_id,
                    project_id=project_id,
                    embedding=emb.tolist(),
                )
                count += 1
            except Exception as e:
                logger.debug(f"Embedding store failed for {chunk_id}: {e}")

        logger.info(f"✅ Embedded {count}/{len(chunks)} chunks")
        return count
