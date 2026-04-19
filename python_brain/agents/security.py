# agents/security.py — scans for vulnerabilities using Gemini 1.5 Flash
# Phase 2: new agent type. Checks for: hardcoded secrets, SQL injection,
# unsafe deserialization, path traversal, insecure dependencies

from langchain_google_genai import ChatGoogleGenerativeAI
from langchain_core.prompts import ChatPromptTemplate
from langchain_core.output_parsers import PydanticOutputParser
from pydantic import BaseModel, Field
import os
import logging

logger = logging.getLogger("mvp.security")

# ── Output Schema ─────────────────────────────────────────────────

class SecurityFinding(BaseModel):
    severity: str = Field(description="critical | high | medium | low | info")
    finding_type: str = Field(description="e.g. hardcoded_secret, sql_injection, path_traversal")
    description: str = Field(description="Clear description of the vulnerability")
    line_hint: str = Field(description="Approximate location or function name")
    recommendation: str = Field(description="How to fix it")

class SecurityReport(BaseModel):
    is_safe: bool = Field(description="True only if zero critical/high findings")
    risk_score: float = Field(ge=0.0, le=10.0, description="Overall risk 0-10")
    findings: list[SecurityFinding] = Field(default_factory=list)
    summary: str = Field(description="One paragraph summary of security posture")

# ── Security Agent ────────────────────────────────────────────────

SECURITY_PROMPT = ChatPromptTemplate.from_messages([
    ("system", """You are a senior application security engineer.
Analyze the provided code for security vulnerabilities.

Check specifically for:
1. Hardcoded secrets, passwords, API keys, tokens
2. SQL injection vulnerabilities
3. Path traversal / directory traversal
4. Unsafe deserialization
5. Command injection
6. Insecure use of eval() or exec()
7. Missing input validation
8. Insecure direct object references
9. Sensitive data exposure in logs
10. Use of deprecated/unsafe cryptography

Be precise. Only report real issues, not theoretical ones.
Respond ONLY with valid JSON matching the schema provided."""),
    ("human", """
TASK / CONTEXT:
{task}

CODE TO ANALYZE:
{context}

SECURITY SCHEMA:
{format_instructions}

Perform security analysis now:
"""),
])


class SecurityAgent:
    def __init__(self):
        self.llm = ChatGoogleGenerativeAI(
            model="gemini-1.5-flash",
            google_api_key=os.getenv("GOOGLE_API_KEY"),
            temperature=0.0,  # deterministic for security analysis
        )
        self.parser = PydanticOutputParser(pydantic_object=SecurityReport)
        self.chain = SECURITY_PROMPT | self.llm | self.parser

    async def run(self, task: str, context: str) -> str:
        logger.info("SecurityAgent scanning...")
        try:
            report = await self.chain.ainvoke({
                "task": task,
                "context": context,
                "format_instructions": self.parser.get_format_instructions(),
            })
            logger.info(
                f"Security scan complete: safe={report.is_safe}, "
                f"risk={report.risk_score:.1f}, findings={len(report.findings)}"
            )
            # Return as formatted string for orchestrator compatibility
            return report.model_dump_json(indent=2)
        except Exception as e:
            logger.error(f"Security scan failed: {e}")
            return f'{{"error": "{str(e)}", "is_safe": false, "risk_score": 10.0}}'
