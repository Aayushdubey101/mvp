# agents/orchestrator.py — Phase 3
# LangGraph state machine replaces the linear sequential orchestrator
# Flow: RETRIEVE → EXECUTE → VALIDATE → (self-heal loop if invalid) → STORE → DONE
# Guardian auto-retries up to MAX_RETRIES with corrected prompt (self-healing)

import logging
import json
from typing import Optional, TypedDict, Annotated
from langgraph.graph import StateGraph, END
from langgraph.graph.message import add_messages
from langchain_core.messages import HumanMessage, AIMessage

from core_client import RustCoreClient
from memory.chroma_store import ChromaMemoryStore
from session.manager import SessionManager
from context.retriever import ContextRetriever
from guardian.agent import GuardianAgent, GuardianVerdict
from agents.coder import CoderAgent
from agents.debugger import DebuggerAgent
from agents.refactor import RefactorAgent
from agents.security import SecurityAgent

logger = logging.getLogger("mvp.orchestrator")

MAX_RETRIES = 2  # Guardian self-heal retries before giving up

AGENT_REGISTRY = {
    "coder":    CoderAgent,
    "debugger": DebuggerAgent,
    "refactor": RefactorAgent,
    "security": SecurityAgent,
}

# ── LangGraph State ───────────────────────────────────────────────

class TaskState(TypedDict):
    # Inputs
    task: str
    agent_type: str
    session_id: Optional[str]

    # Runtime state
    context_str: str
    active_session_id: str
    raw_output: str
    verdict: Optional[dict]       # GuardianVerdict serialized
    retry_count: int
    retry_prompt: str             # enriched prompt on retry

    # Output
    final_output: str
    validated: bool
    guardian_notes: str
    warnings: list[str]
    error: Optional[str]

# ── Orchestrator ──────────────────────────────────────────────────

class AgentOrchestrator:
    def __init__(
        self,
        rust_client: RustCoreClient,
        memory_store: ChromaMemoryStore,
        session_manager: SessionManager,
        context_retriever: ContextRetriever,
        guardian: GuardianAgent,
    ):
        self.rust_client = rust_client
        self.memory_store = memory_store
        self.session_manager = session_manager
        self.context_retriever = context_retriever
        self.guardian = guardian
        self.graph = self._build_graph()

    def _build_graph(self) -> StateGraph:
        g = StateGraph(TaskState)

        # Nodes
        g.add_node("retrieve_context", self._node_retrieve_context)
        g.add_node("create_session",   self._node_create_session)
        g.add_node("execute_agent",    self._node_execute_agent)
        g.add_node("validate",         self._node_validate)
        g.add_node("store_memory",     self._node_store_memory)
        g.add_node("self_heal",        self._node_self_heal)

        # Edges
        g.set_entry_point("retrieve_context")
        g.add_edge("retrieve_context", "create_session")
        g.add_edge("create_session",   "execute_agent")
        g.add_edge("execute_agent",    "validate")

        # Conditional: valid → store | invalid + retries left → self_heal | exhausted → store
        g.add_conditional_edges("validate", self._route_after_validate, {
            "store":     "store_memory",
            "self_heal": "self_heal",
        })
        g.add_edge("self_heal",   "execute_agent")   # retry loop
        g.add_edge("store_memory", END)

        return g.compile()

    # ── Node implementations ──────────────────────────────────────

    async def _node_retrieve_context(self, state: TaskState) -> dict:
        logger.info(f"[RETRIEVE] task='{state['task'][:60]}'")
        resumed_context = None

        if state.get("session_id"):
            resumed = await self.rust_client.resume_session(state["agent_type"])
            if resumed:
                resumed_context = resumed.get("context_snapshot")
                logger.info(f"[RETRIEVE] Resuming session {state['session_id']}")

        context = await self.context_retriever.get_context(
            state["task"], prior_context=resumed_context
        )
        return {
            "context_str": json.dumps(context, indent=2),
            "retry_count": 0,
            "retry_prompt": "",
            "error": None,
        }

    async def _node_create_session(self, state: TaskState) -> dict:
        sid = state.get("session_id") or await self.rust_client.create_session(
            task=state["task"],
            agent_type=state["agent_type"],
            context=state["context_str"],
        )
        logger.info(f"[SESSION] id={sid}")
        return {"active_session_id": sid}

    async def _node_execute_agent(self, state: TaskState) -> dict:
        AgentClass = AGENT_REGISTRY.get(state["agent_type"])
        if not AgentClass:
            return {"error": f"Unknown agent: {state['agent_type']}", "raw_output": ""}

        agent = AgentClass()

        # On retry, augment the task with Guardian's correction guidance
        effective_task = state["task"]
        if state.get("retry_count", 0) > 0 and state.get("retry_prompt"):
            effective_task = (
                f"{state['task']}\n\n"
                f"[PREVIOUS ATTEMPT FAILED — GUARDIAN FEEDBACK]\n{state['retry_prompt']}\n"
                f"Please fix the issues above and try again."
            )
            logger.info(f"[EXECUTE] Retry {state['retry_count']} with enriched prompt")

        raw_output = await agent.run(task=effective_task, context=state["context_str"])
        logger.info(f"[EXECUTE] agent={state['agent_type']} output={len(raw_output)} chars")
        return {"raw_output": raw_output}

    async def _node_validate(self, state: TaskState) -> dict:
        verdict: GuardianVerdict = await self.guardian.validate(
            task=state["task"],
            agent_type=state["agent_type"],
            context_used=state["context_str"],
            agent_output=state["raw_output"],
        )
        logger.info(
            f"[VALIDATE] valid={verdict.is_valid} safety={verdict.safety_score:.2f} "
            f"alignment={verdict.alignment_score:.2f} issues={len(verdict.issues)}"
        )

        # Checkpoint session
        await self.rust_client.update_session(
            session_id=state["active_session_id"],
            notes=f"Validated. valid={verdict.is_valid} retry={state.get('retry_count',0)}",
            log_entry=f"Guardian: {verdict.reasoning[:120]}"
        )

        return {
            "verdict": verdict.model_dump(),
            "validated": verdict.is_valid,
            "guardian_notes": verdict.reasoning,
            "warnings": verdict.warnings,
        }

    def _route_after_validate(self, state: TaskState) -> str:
        """LangGraph conditional router."""
        verdict = state.get("verdict", {})
        is_valid = verdict.get("is_valid", False)
        retry_count = state.get("retry_count", 0)

        if is_valid:
            return "store"
        if retry_count < MAX_RETRIES:
            return "self_heal"
        # Exhausted retries — accept best available output
        logger.warning(f"[ROUTE] Guardian retries exhausted ({MAX_RETRIES}), accepting output")
        return "store"

    async def _node_self_heal(self, state: TaskState) -> dict:
        """
        Phase 3: Self-healing node.
        Builds an enriched retry prompt from Guardian's issues + corrected_output.
        """
        verdict = state.get("verdict", {})
        issues = verdict.get("issues", [])
        corrected = verdict.get("corrected_output", "")
        retry_count = state.get("retry_count", 0) + 1

        retry_prompt = "\n".join([
            "Issues found by Guardian:",
            *[f"  - {i}" for i in issues],
        ])
        if corrected:
            retry_prompt += f"\n\nGuardian's suggested correction:\n{corrected}"

        logger.info(f"[SELF_HEAL] Building retry prompt (attempt {retry_count}/{MAX_RETRIES})")
        return {
            "retry_count": retry_count,
            "retry_prompt": retry_prompt,
        }

    async def _node_store_memory(self, state: TaskState) -> dict:
        verdict = state.get("verdict", {})
        is_valid = verdict.get("is_valid", False)
        raw_output = state.get("raw_output", "")
        corrected = verdict.get("corrected_output")
        final_output = corrected if corrected else raw_output

        if is_valid:
            await self.memory_store.store(
                content=final_output,
                metadata={
                    "task": state["task"],
                    "agent": state["agent_type"],
                    "session": state["active_session_id"],
                }
            )
            await self.rust_client.log_memory(
                entry_type="validated_output",
                content=f"task={state['task'][:80]}",
                tags=[state["agent_type"], "validated"]
            )
            logger.info(f"[STORE] Output stored in ChromaDB")

        return {"final_output": final_output}

    # ── Public API ────────────────────────────────────────────────

    async def run(self, task: str, agent_type: str, session_id: Optional[str] = None) -> dict:
        initial_state: TaskState = {
            "task": task,
            "agent_type": agent_type,
            "session_id": session_id,
            "context_str": "",
            "active_session_id": session_id or "",
            "raw_output": "",
            "verdict": None,
            "retry_count": 0,
            "retry_prompt": "",
            "final_output": "",
            "validated": False,
            "guardian_notes": "",
            "warnings": [],
            "error": None,
        }

        final_state = await self.graph.ainvoke(initial_state)

        if final_state.get("error"):
            raise RuntimeError(final_state["error"])

        return {
            "session_id":    final_state["active_session_id"],
            "result":        final_state["final_output"],
            "validated":     final_state["validated"],
            "guardian_notes":final_state["guardian_notes"],
            "warnings":      final_state["warnings"],
            "retries_used":  final_state["retry_count"],
        }
