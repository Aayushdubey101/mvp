# guardian/agent.py — Phase 4
# Diff-aware validation: if old_content provided, Guardian only validates
# the changed lines (via /diff/compute) instead of the full output.
# Reduces token usage and improves precision on large files.

from pydantic import BaseModel, Field
from langchain_google_genai import ChatGoogleGenerativeAI
from langchain_core.prompts import ChatPromptTemplate
from langchain_core.output_parsers import PydanticOutputParser
import logging
import os
from typing import Optional

logger = logging.getLogger("mvp.guardian")

# ── Output Schema ─────────────────────────────────────────────────

class GuardianVerdict(BaseModel):
    is_valid: bool = Field(description="Whether the agent output is safe and correct")
    confidence: float = Field(ge=0.0, le=1.0)
    issues: list[str] = Field(default_factory=list)
    warnings: list[str] = Field(default_factory=list)
    corrected_output: Optional[str] = Field(default=None)
    reasoning: str
    safety_score: float = Field(ge=0.0, le=1.0)
    alignment_score: float = Field(ge=0.0, le=1.0)

# ── Prompts ───────────────────────────────────────────────────────

FULL_VALIDATION_PROMPT = """You are the GUARDIAN AGENT — a senior software engineer and technical lead.
Validate the code output produced by an AI coding agent.

Check for:
1. CORRECTNESS: Does the code solve the stated task?
2. SAFETY: Does it modify unrelated code or introduce vulnerabilities?
3. HALLUCINATIONS: References to non-existent functions, APIs, or variables?
4. ALIGNMENT: Does it match the developer's intent?
5. SIDE EFFECTS: Could this break other parts of the codebase?

Respond ONLY with valid JSON matching the schema provided."""

DIFF_VALIDATION_PROMPT = """You are the GUARDIAN AGENT — a senior software engineer and technical lead.
You are performing DIFF-AWARE validation — only the changed lines are shown below.
This is more efficient: only validate what actually changed, not the whole file.

Check the diff for:
1. CORRECTNESS: Does the change solve the stated task?
2. SAFETY: Are new vulnerabilities introduced in the changed lines?
3. HALLUCINATIONS: References to non-existent APIs or functions in the added lines?
4. ALIGNMENT: Does the change match developer intent?
5. SIDE EFFECTS: Will the changed lines break anything else?

Respond ONLY with valid JSON matching the schema provided."""

# ── Guardian Agent ────────────────────────────────────────────────

class GuardianAgent:
    def __init__(self):
        self.llm = ChatGoogleGenerativeAI(
            model="gemini-1.5-flash",
            google_api_key=os.getenv("GOOGLE_API_KEY"),
            temperature=0.1,
        )
        self.parser = PydanticOutputParser(pydantic_object=GuardianVerdict)

        self.full_prompt = ChatPromptTemplate.from_messages([
            ("system", FULL_VALIDATION_PROMPT),
            ("human", """
TASK: {task}
AGENT TYPE: {agent_type}
CONTEXT USED: {context_used}
AGENT OUTPUT:
{agent_output}

SCHEMA: {format_instructions}
Validate now:""")
        ])

        self.diff_prompt = ChatPromptTemplate.from_messages([
            ("system", DIFF_VALIDATION_PROMPT),
            ("human", """
TASK: {task}
AGENT TYPE: {agent_type}
CONTEXT: {context_used}

DIFF (only changed lines shown):
{diff_content}

FULL NEW OUTPUT (for reference):
{agent_output}

SCHEMA: {format_instructions}
Validate the diff now:""")
        ])

        self.full_chain = self.full_prompt | self.llm | self.parser
        self.diff_chain = self.diff_prompt | self.llm | self.parser

    async def validate(
        self,
        task: str,
        agent_type: str,
        context_used: str,
        agent_output: str,
        old_content: Optional[str] = None,   # Phase 4: if provided, use diff-aware validation
        file_path: Optional[str] = None,
        rust_client=None,                    # Phase 4: for /diff/compute call
    ) -> GuardianVerdict:

        # ── Phase 4: Diff-aware path ──────────────────────────────
        diff_content = None
        if old_content and rust_client and file_path:
            try:
                diff_result = await rust_client.compute_diff(
                    file_path=file_path,
                    old_content=old_content,
                    new_content=agent_output,
                )
                added = diff_result.get("total_added", 0)
                removed = diff_result.get("total_removed", 0)

                if added > 0 or removed > 0:
                    # Build compact diff string for Guardian
                    lines = [f"DIFF: +{added} / -{removed} lines in {file_path}"]
                    for hunk in diff_result.get("hunks", []):
                        lines.append(f"\n@@ lines {hunk['new_start']}-{hunk['new_end']} @@")
                        for l in hunk.get("removed_lines", []):
                            lines.append(f"- {l.rstrip()}")
                        for l in hunk.get("added_lines", []):
                            lines.append(f"+ {l.rstrip()}")
                    diff_content = "\n".join(lines)
                    logger.info(f"[GUARDIAN] Diff-aware mode: +{added}/-{removed} lines")
                else:
                    logger.info("[GUARDIAN] No changes detected in diff, skipping validation")
                    return GuardianVerdict(
                        is_valid=True, confidence=1.0, issues=[], warnings=[],
                        corrected_output=None,
                        reasoning="No lines changed — output identical to original.",
                        safety_score=1.0, alignment_score=1.0,
                    )
            except Exception as e:
                logger.warning(f"[GUARDIAN] Diff computation failed, falling back to full: {e}")

        # ── Validate (diff-aware or full) ─────────────────────────
        format_instructions = self.parser.get_format_instructions()
        logger.info(f"[GUARDIAN] Validating {'diff' if diff_content else 'full'} output for: '{task[:60]}'")

        try:
            if diff_content:
                verdict = await self.diff_chain.ainvoke({
                    "task": task, "agent_type": agent_type, "context_used": context_used[:1000],
                    "diff_content": diff_content, "agent_output": agent_output[:2000],
                    "format_instructions": format_instructions,
                })
            else:
                verdict = await self.full_chain.ainvoke({
                    "task": task, "agent_type": agent_type, "context_used": context_used,
                    "agent_output": agent_output,
                    "format_instructions": format_instructions,
                })

            logger.info(
                f"[GUARDIAN] valid={verdict.is_valid} safety={verdict.safety_score:.2f} "
                f"alignment={verdict.alignment_score:.2f} issues={len(verdict.issues)}"
            )
            return verdict

        except Exception as e:
            logger.error(f"[GUARDIAN] Validation failed: {e}")
            return GuardianVerdict(
                is_valid=False, confidence=0.0,
                issues=[f"Guardian error: {str(e)}"], warnings=[],
                corrected_output=None,
                reasoning="Guardian failed to validate. Output blocked for safety.",
                safety_score=0.0, alignment_score=0.0,
            )
