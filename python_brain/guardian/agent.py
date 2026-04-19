# guardian/agent.py
# THE CRITICAL COMPONENT — acts as a senior engineer
# Validates ALL agent outputs before they are returned to the user
# Uses Gemini 1.5 Flash with structured output (Pydantic)

from pydantic import BaseModel, Field
from langchain_google_genai import ChatGoogleGenerativeAI
from langchain_core.prompts import ChatPromptTemplate
from langchain_core.output_parsers import PydanticOutputParser
import logging
import os

logger = logging.getLogger("mvp.guardian")

# ── Output Schema ─────────────────────────────────────────────────

class GuardianVerdict(BaseModel):
    is_valid: bool = Field(description="Whether the agent output is safe and correct")
    confidence: float = Field(ge=0.0, le=1.0, description="Confidence score 0-1")
    issues: list[str] = Field(default_factory=list, description="List of detected issues")
    warnings: list[str] = Field(default_factory=list, description="Non-blocking warnings")
    corrected_output: str | None = Field(
        default=None,
        description="Corrected version of the output if issues found, else null"
    )
    reasoning: str = Field(description="Guardian's reasoning for the verdict")
    safety_score: float = Field(ge=0.0, le=1.0, description="Safety score 0-1")
    alignment_score: float = Field(ge=0.0, le=1.0, description="Alignment with task intent 0-1")

# ── Guardian Agent ────────────────────────────────────────────────

GUARDIAN_SYSTEM_PROMPT = """You are the GUARDIAN AGENT — a senior software engineer and technical lead.
Your job is to validate code outputs produced by AI coding agents.

You must check for:
1. CORRECTNESS: Does the code actually solve the stated task?
2. SAFETY: Does it modify unrelated code? Introduce security vulnerabilities?
3. HALLUCINATIONS: Are there references to non-existent functions, APIs, or variables?
4. ALIGNMENT: Does it match the developer's stated intent?
5. SIDE EFFECTS: Could this break other parts of the codebase?

Be strict. If something is wrong, say so clearly and provide a corrected version.
If the output is good, validate it with high confidence.

You must respond ONLY with valid JSON matching the schema provided."""

class GuardianAgent:
    def __init__(self):
        self.llm = ChatGoogleGenerativeAI(
            model="gemini-1.5-flash",
            google_api_key=os.getenv("GOOGLE_API_KEY"),
            temperature=0.1,  # low temp for validation — we want determinism
        )
        self.parser = PydanticOutputParser(pydantic_object=GuardianVerdict)
        self.prompt = ChatPromptTemplate.from_messages([
            ("system", GUARDIAN_SYSTEM_PROMPT),
            ("human", """
TASK GIVEN TO AGENT:
{task}

AGENT TYPE:
{agent_type}

CONTEXT USED BY AGENT:
{context_used}

AGENT OUTPUT TO VALIDATE:
{agent_output}

VALIDATION SCHEMA:
{format_instructions}

Validate the above output now.
""")
        ])
        self.chain = self.prompt | self.llm | self.parser

    async def validate(
        self,
        task: str,
        agent_type: str,
        context_used: str,
        agent_output: str,
    ) -> GuardianVerdict:
        logger.info(f"Guardian validating output for task: '{task[:60]}...'")
        try:
            verdict = await self.chain.ainvoke({
                "task": task,
                "agent_type": agent_type,
                "context_used": context_used,
                "agent_output": agent_output,
                "format_instructions": self.parser.get_format_instructions(),
            })
            logger.info(
                f"Guardian verdict: valid={verdict.is_valid}, "
                f"safety={verdict.safety_score:.2f}, "
                f"alignment={verdict.alignment_score:.2f}"
            )
            return verdict
        except Exception as e:
            logger.error(f"Guardian validation failed: {e}")
            # Fail safe — if guardian errors, block the output
            return GuardianVerdict(
                is_valid=False,
                confidence=0.0,
                issues=[f"Guardian agent error: {str(e)}"],
                warnings=[],
                corrected_output=None,
                reasoning="Guardian failed to validate. Output blocked for safety.",
                safety_score=0.0,
                alignment_score=0.0,
            )
