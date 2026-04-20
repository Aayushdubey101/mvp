# agents/tester.py — Phase 5: Test generation agent
# Generates pytest (Python) or #[test] (Rust) tests from a code chunk

from langchain_google_genai import ChatGoogleGenerativeAI
from langchain_core.prompts import ChatPromptTemplate
import os
import logging

logger = logging.getLogger("mvp.tester")

TESTER_PROMPT = ChatPromptTemplate.from_messages([
    ("system", """You are a senior test engineer specializing in writing thorough unit tests.
Given a code chunk and task description, write complete, runnable tests.

Rules:
- For Python code: use pytest with descriptive test function names
- For Rust code: use #[cfg(test)] mod tests with #[test] functions
- Cover: happy path, edge cases, error cases
- Tests must be self-contained — include any necessary imports/mocks
- Do NOT test private implementation details, only public interfaces
- Return ONLY the test code, no explanation"""),
    ("human", """TASK / WHAT TO TEST:
{task}

CODE CONTEXT:
{context}

Write comprehensive tests now:"""),
])


class TesterAgent:
    def __init__(self):
        self.llm = ChatGoogleGenerativeAI(
            model="gemini-1.5-flash",
            google_api_key=os.getenv("GOOGLE_API_KEY"),
            temperature=0.2,
        )
        self.chain = TESTER_PROMPT | self.llm

    async def run(self, task: str, context: str) -> str:
        logger.info("TesterAgent generating tests...")
        result = await self.chain.ainvoke({"task": task, "context": context})
        return result.content
