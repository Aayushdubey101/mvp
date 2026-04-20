# agents/orchestrator.py — Phase 4
# Multi-agent parallelism: when agent_type is "parallel",
# CoderAgent and SecurityAgent run SIMULTANEOUSLY via asyncio.gather()
# LangGraph state machine unchanged — parallel execution happens inside execute_agent node

import logging
import json
import asyncio
from typing import Optional, TypedDict
from langgraph.graph import StateGraph, END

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

MAX_RETRIES = 2

AGENT_REGISTRY = {
    "coder":    CoderAgent,
    "debugger": DebuggerAgent,
    "refactor": RefactorAgent,
    "security": SecurityAgent,
}

# ── LangGraph State ───────────────────────────────────────────────

class TaskState(TypedDict):
    task: str
    agent_type: str
    session_id: Optional[str]
    context_str: str
    active_session_id: str
    raw_output: str
    verdict: Optional[dict]
    retry_count: int
    retry_prompt: str
    final_output: str
    validated: bool
    guardian_notes: str
    warnings: list[str]
    error: Optional[str]
    parallel_results: Optional[dict]   # Phase 4: stores coder+security outputs

# ── Orchestrator ──────────────────────────────────────────────────

class AgentOrchestrator:
    def __init__(self, rust_client, memory_store, session_manager, context_retriever, guardian):
        self.rust_client = rust_client
        self.memory_store = memory_store
        self.session_manager = session_manager
        self.context_retriever = context_retriever
        self.guardian = guardian
        self.graph = self._build_graph()

    def _build_graph(self):
        g = StateGraph(TaskState)
        g.add_node("retrieve_context", self._node_retrieve_context)
        g.add_node("create_session",   self._node_create_session)
        g.add_node("execute_agent",    self._node_execute_agent)
        g.add_node("validate",         self._node_validate)
        g.add_node("store_memory",     self._node_store_memory)
        g.add_node("self_heal",        self._node_self_heal)

        g.set_entry_point("retrieve_context")
        g.add_edge("retrieve_context", "create_session")
        g.add_edge("create_session",   "execute_agent")
        g.add_edge("execute_agent",    "validate")
        g.add_conditional_edges("validate", self._route_after_validate, {
            "store":     "store_memory",
            "self_heal": "self_heal",
        })
        g.add_edge("self_heal",    "execute_agent")
        g.add_edge("store_memory", END)
        return g.compile()

    # ── Nodes ─────────────────────────────────────────────────────

    async def _node_retrieve_context(self, state: TaskState) -> dict:
        logger.info(f"[RETRIEVE] task='{state['task'][:60]}'")
        resumed_context = None
        if state.get("session_id"):
            resumed = await self.rust_client.resume_session(state["agent_type"])
            if resumed:
                resumed_context = resumed.get("context_snapshot")

        context = await self.context_retriever.get_context(state["task"], prior_context=resumed_context)
        return {"context_str": json.dumps(context, indent=2), "retry_count": 0, "retry_prompt": "", "error": None, "parallel_results": None}

    async def _node_create_session(self, state: TaskState) -> dict:
        sid = state.get("session_id") or await self.rust_client.create_session(
            task=state["task"], agent_type=state["agent_type"], context=state["context_str"],
        )
        return {"active_session_id": sid}

    async def _node_execute_agent(self, state: TaskState) -> dict:
        """
        Phase 4: if agent_type == 'parallel', run CoderAgent + SecurityAgent concurrently.
        Otherwise run the single specified agent.
        """
        effective_task = state["task"]
        if state.get("retry_count", 0) > 0 and state.get("retry_prompt"):
            effective_task = (
                f"{state['task']}\n\n"
                f"[PREVIOUS ATTEMPT FAILED — GUARDIAN FEEDBACK]\n{state['retry_prompt']}\n"
                f"Please fix the issues above and try again."
            )

        if state["agent_type"] == "parallel":
            return await self._run_parallel(effective_task, state["context_str"])

        AgentClass = AGENT_REGISTRY.get(state["agent_type"])
        if not AgentClass:
            return {"error": f"Unknown agent: {state['agent_type']}", "raw_output": ""}

        raw_output = await AgentClass().run(task=effective_task, context=state["context_str"])
        logger.info(f"[EXECUTE] agent={state['agent_type']} output={len(raw_output)} chars")
        return {"raw_output": raw_output}

    async def _run_parallel(self, task: str, context_str: str) -> dict:
        """
        Phase 4: CoderAgent and SecurityAgent run simultaneously.
        Results are merged — coder output first, then security findings appended.
        """
        logger.info("[PARALLEL] Running CoderAgent + SecurityAgent concurrently")

        coder_task    = asyncio.create_task(CoderAgent().run(task=task, context=context_str))
        security_task = asyncio.create_task(SecurityAgent().run(task=task, context=context_str))

        coder_out, security_out = await asyncio.gather(coder_task, security_task, return_exceptions=True)

        if isinstance(coder_out, Exception):
            logger.error(f"[PARALLEL] CoderAgent failed: {coder_out}")
            coder_out = f"[CoderAgent error: {coder_out}]"
        if isinstance(security_out, Exception):
            logger.error(f"[PARALLEL] SecurityAgent failed: {security_out}")
            security_out = f"[SecurityAgent error: {security_out}]"

        merged = (
            f"=== CODER OUTPUT ===\n{coder_out}\n\n"
            f"=== SECURITY SCAN ===\n{security_out}"
        )
        logger.info(f"[PARALLEL] Both agents complete. merged={len(merged)} chars")
        return {
            "raw_output": merged,
            "parallel_results": {"coder": coder_out, "security": security_out},
        }

    async def _node_validate(self, state: TaskState) -> dict:
        verdict: GuardianVerdict = await self.guardian.validate(
            task=state["task"],
            agent_type=state["agent_type"],
            context_used=state["context_str"],
            agent_output=state["raw_output"],
        )
        logger.info(f"[VALIDATE] valid={verdict.is_valid} safety={verdict.safety_score:.2f} alignment={verdict.alignment_score:.2f}")
        await self.rust_client.update_session(
            session_id=state["active_session_id"],
            notes=f"Validated. valid={verdict.is_valid} retry={state.get('retry_count',0)}",
            log_entry=f"Guardian: {verdict.reasoning[:120]}"
        )
        return {"verdict": verdict.model_dump(), "validated": verdict.is_valid,
                "guardian_notes": verdict.reasoning, "warnings": verdict.warnings}

    def _route_after_validate(self, state: TaskState) -> str:
        verdict = state.get("verdict", {})
        if verdict.get("is_valid", False):
            return "store"
        if state.get("retry_count", 0) < MAX_RETRIES:
            return "self_heal"
        logger.warning(f"[ROUTE] Retries exhausted, accepting output")
        return "store"

    async def _node_self_heal(self, state: TaskState) -> dict:
        verdict = state.get("verdict", {})
        issues = verdict.get("issues", [])
        corrected = verdict.get("corrected_output", "")
        retry_count = state.get("retry_count", 0) + 1
        retry_prompt = "Issues found by Guardian:\n" + "\n".join(f"  - {i}" for i in issues)
        if corrected:
            retry_prompt += f"\n\nGuardian's suggested correction:\n{corrected}"
        logger.info(f"[SELF_HEAL] Retry {retry_count}/{MAX_RETRIES}")
        return {"retry_count": retry_count, "retry_prompt": retry_prompt}

    async def _node_store_memory(self, state: TaskState) -> dict:
        verdict = state.get("verdict", {})
        is_valid = verdict.get("is_valid", False)
        final_output = verdict.get("corrected_output") or state.get("raw_output", "")

        if is_valid:
            await self.memory_store.store(
                content=final_output,
                metadata={"task": state["task"], "agent": state["agent_type"],
                          "session": state["active_session_id"]}
            )
            await self.rust_client.log_memory(
                entry_type="validated_output",
                content=f"task={state['task'][:80]}",
                tags=[state["agent_type"], "validated"]
            )
        return {"final_output": final_output}

    # ── Public API ────────────────────────────────────────────────

    async def run(self, task: str, agent_type: str, session_id: Optional[str] = None) -> dict:
        initial: TaskState = {
            "task": task, "agent_type": agent_type, "session_id": session_id,
            "context_str": "", "active_session_id": session_id or "",
            "raw_output": "", "verdict": None, "retry_count": 0, "retry_prompt": "",
            "final_output": "", "validated": False, "guardian_notes": "",
            "warnings": [], "error": None, "parallel_results": None,
        }
        final = await self.graph.ainvoke(initial)
        if final.get("error"):
            raise RuntimeError(final["error"])
        return {
            "session_id":      final["active_session_id"],
            "result":          final["final_output"],
            "validated":       final["validated"],
            "guardian_notes":  final["guardian_notes"],
            "warnings":        final["warnings"],
            "retries_used":    final["retry_count"],
            "parallel_results":final.get("parallel_results"),
        }
