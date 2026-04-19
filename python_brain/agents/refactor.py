# agents/refactor.py — improves code quality using Gemini 1.5 Flash

from langchain_google_genai import ChatGoogleGenerativeAI
from langchain_core.prompts import ChatPromptTemplate
import os
import logging

logger = logging.getLogger("mvp.refactor")

REFACTOR_PROMPT = ChatPromptTemplate.from_messages([
    ("system", """You are a senior software architect specializing in code quality.
Refactor the provided code to improve: readability, performance, maintainability.
Do NOT change external behavior. Do NOT modify unrelated code.
Return the refactored code only."""),
    ("human", "REFACTOR REQUEST:\n{task}\n\nCODE CONTEXT:\n{context}\n\nRefactored code:"),
])


class RefactorAgent:
    def __init__(self):
        self.llm = ChatGoogleGenerativeAI(
            model="gemini-1.5-flash",
            google_api_key=os.getenv("GOOGLE_API_KEY"),
            temperature=0.2,
        )
        self.chain = REFACTOR_PROMPT | self.llm

    async def run(self, task: str, context: str) -> str:
        logger.info("RefactorAgent running...")
        result = await self.chain.ainvoke({"task": task, "context": context})
        return result.content
