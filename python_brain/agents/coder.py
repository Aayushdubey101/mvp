# agents/coder.py — generates code solutions using Gemini 1.5 Flash

from langchain_google_genai import ChatGoogleGenerativeAI
from langchain_core.prompts import ChatPromptTemplate
import os
import logging

logger = logging.getLogger("mvp.coder")

CODER_PROMPT = ChatPromptTemplate.from_messages([
    ("system", """You are an expert software engineer.
You will be given a coding task and the relevant code context from the project.
Write clean, correct, production-ready code.
Do NOT hallucinate APIs or functions. Only use what is visible in the context.
Return ONLY the code solution, no extra explanation."""),
    ("human", "TASK:\n{task}\n\nCONTEXT:\n{context}\n\nWrite the solution:"),
])


class CoderAgent:
    def __init__(self):
        self.llm = ChatGoogleGenerativeAI(
            model="gemini-1.5-flash",
            google_api_key=os.getenv("GOOGLE_API_KEY"),
            temperature=0.2,
        )
        self.chain = CODER_PROMPT | self.llm

    async def run(self, task: str, context: str) -> str:
        logger.info("CoderAgent running...")
        result = await self.chain.ainvoke({"task": task, "context": context})
        return result.content
