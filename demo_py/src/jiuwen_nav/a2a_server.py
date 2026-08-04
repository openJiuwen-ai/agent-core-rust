"""
A2A server for jiuwen_nav — exposes navigation agent via JSONRPC protocol.

Supports both streaming (SSE) and non-streaming (SendMessage) modes:
- stream_handler: yields intermediate AgentResult chunks via SSE
- invoke_handler: returns complete AgentResult for non-streaming clients

Launch: python -m src.jiuwen_nav.a2a_server
"""

import asyncio
import logging
from collections.abc import AsyncIterator

# Import src.config BEFORE any openjiuwen import — see note in
# jiuwen_nav/agent.py. The SDK builds its file log handlers on first
# `import openjiuwen.*` using the default log_path (./logs/), so src.config's
# log_path pin must run first to keep traces under ~/.jiuwen_agents/logs/.
from src.config import get_config

from openjiuwen.core.controller.schema.task import TaskStatus
from openjiuwen.core.single_agent.schema.agent_card import AgentCard
from openjiuwen.core.single_agent.schema.agent_result import AgentResult, Artifact, Part
from openjiuwen.extensions.a2a.a2a_server import A2AServer

from src.jiuwen_nav.agent import JiuwenNavAgent

logger = logging.getLogger(__name__)

NAV_AGENT_CARD = AgentCard(
    id="jiuwen_nav",
    name="jiuwen_nav",
    description="导航路线规划 agent。仅提供高德驾车路径规划能力（输入起点终点地名→返回路线距离时长转弯指示）。适用于路线规划、驾车导航、出行建议。非导航问题无法处理。",
)


async def nav_invoke_handler(inputs: dict) -> AgentResult:
    """Invoke handler for jiuwen_nav A2A server (non-streaming)."""
    config = get_config()
    agent = JiuwenNavAgent(config=config, session_id=inputs.get("conversation_id", "a2a_nav"), tool_mode=config.amap_tool_mode)

    query = inputs.get("query", "")
    if not query:
        return AgentResult(
            status=TaskStatus.FAILED,
            artifacts=[Artifact(artifactId="error", parts=[Part(text="Empty query")])],
        )

    result = await agent.invoke(query)

    if result.get("success"):
        response = result.get("response", "")
        return AgentResult(
            status=TaskStatus.COMPLETED,
            artifacts=[Artifact(artifactId="nav_result", parts=[Part(text=response)])],
        )
    else:
        error_msg = result.get("error", "Unknown error")
        return AgentResult(
            status=TaskStatus.FAILED,
            artifacts=[Artifact(artifactId="error", parts=[Part(text=error_msg)])],
        )


async def nav_stream_handler(inputs: dict) -> AsyncIterator[AgentResult]:
    """Stream handler for jiuwen_nav A2A server (SSE mode).

    Yields intermediate AgentResult chunks with WORKING status as the
    agent produces output, then a final COMPLETED/FAILED result.
    """
    config = get_config()
    agent = JiuwenNavAgent(config=config, session_id=inputs.get("conversation_id", "a2a_nav"), tool_mode=config.amap_tool_mode)

    query = inputs.get("query", "")
    if not query:
        yield AgentResult(
            status=TaskStatus.FAILED,
            artifacts=[Artifact(artifactId="error", parts=[Part(text="Empty query")])],
        )
        return

    async for chunk in agent.stream(query):
        chunk_type = chunk.get("type", "")

        if chunk_type == "stream":
            content = chunk.get("content", "")
            if content:
                yield AgentResult(
                    status=TaskStatus.WORKING,
                    artifacts=[Artifact(artifactId="nav_chunk", parts=[Part(text=content)])],
                )

        elif chunk_type == "done":
            response = chunk.get("response", "")
            yield AgentResult(
                status=TaskStatus.COMPLETED,
                artifacts=[Artifact(artifactId="nav_result", parts=[Part(text=response)])],
            )

        elif chunk_type == "error":
            error_msg = chunk.get("message", "Unknown error")
            yield AgentResult(
                status=TaskStatus.FAILED,
                artifacts=[Artifact(artifactId="error", parts=[Part(text=error_msg)])],
            )


def create_nav_a2a_server() -> A2AServer:
    """Create A2A server for jiuwen_nav with both invoke and stream handlers."""
    config = get_config()

    server = A2AServer(
        agent_card=NAV_AGENT_CARD,
        adapter_id="jiuwen-nav-a2a",
        invoke_handler=nav_invoke_handler,
        stream_handler=nav_stream_handler,
        interface_url=f"http://127.0.0.1:{config.nav_port}/a2a/jsonrpc/",
        protocol_binding="JSONRPC",
        rpc_url="/a2a/jsonrpc/",
    )

    logger.info(f"jiuwen_nav A2A server created, port={config.nav_port}")
    return server


async def run_server():
    """Run the jiuwen_nav A2A server."""
    config = get_config()
    server = create_nav_a2a_server()
    await server.start(host="0.0.0.0", port=config.nav_port)


def main():
    """CLI entry point."""
    logging.basicConfig(level=logging.INFO)
    asyncio.run(run_server())


if __name__ == "__main__":
    main()