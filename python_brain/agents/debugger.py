# agents/debugger.py — identifies and fixes bugs using Gemini 1.5 Flash

from langchain_google_genai import ChatGoogleGenerativeAI
from langchain_core.prompts import ChatPromptTemplate
import os
import logging

logger = logging.getLogger("mvp.debugger")

DEBUGGER_PROMPT = ChatPromptTemplate.from_messages([
    ("system", """You are a senior debugging expert.
Analyze the code context provided, identify the root cause of the issue described,
and return a corrected version of the relevant code.
Be precise. Do NOT modify unrelated code."""),
    ("human", "ISSUE:\n{task}\n\nCODE CONTEXT:\n{context}\n\nFixed code:"),
])


class DebuggerAgent:
    def __init__(self):
        self.llm = ChatGoogleGenerativeAI(
            model="gemini-1.5-flash",
            google_api_key=os.getenv("GOOGLE_API_KEY"),
            temperature=0.1,
        )
        self.chain = DEBUGGER_PROMPT | self.llm

    async def run(self, task: str, context: str) -> str:
        logger.info("DebuggerAgent running...")
        result = await self.chain.ainvoke({"task": task, "context": context})
        return result.content
