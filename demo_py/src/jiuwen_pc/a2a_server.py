"""
A2A server for jiuwen_pc — exposes PC control agent via JSONRPC protocol.

Supports both streaming (SSE) and non-streaming (SendMessage) modes:
- stream_handler: yields intermediate AgentResult chunks via SSE
- invoke_handler: returns complete AgentResult for non-streaming clients

Launch: python -m src.jiuwen_pc.a2a_server
"""

import asyncio
import logging
import signal
from collections.abc import AsyncIterator

# Import src.config BEFORE any openjiuwen import — see note in
# jiuwen_nav/agent.py. The SDK builds its file log handlers on first
# `import openjiuwen.*` using the default log_path (./logs/), so src.config's
# log_path pin must run first to keep traces under ~/.jiuwen_agents/logs/.
from src.config import get_config

from src.jiuwen_pc._core import (
    TaskStatus,
    AgentCard,
    AgentResult,
    Artifact,
    Part,
    A2AServer,
)

from src.jiuwen_pc.agent import JiuwenPCAgent

logger = logging.getLogger(__name__)

PC_AGENT_CARD = AgentCard(
    id="jiuwen_pc",
    name="jiuwen_pc",
    description="PC control agent specialized in system operations, command execution, GUI automation, and desktop manipulation. Use this agent when you need to run bash commands, manage files, monitor processes, control mouse/keyboard, take screenshots, or perform OCR.",
)


async def pc_invoke_handler(inputs: dict) -> AgentResult:
    """Invoke handler for jiuwen_pc A2A server (non-streaming)."""
    config = get_config()
    agent = JiuwenPCAgent(config=config, session_id=inputs.get("conversation_id", "a2a_pc"))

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
            artifacts=[Artifact(artifactId="pc_result", parts=[Part(text=response)])],
        )
    else:
        error_msg = result.get("error", "Unknown error")
        return AgentResult(
            status=TaskStatus.FAILED,
            artifacts=[Artifact(artifactId="error", parts=[Part(text=error_msg)])],
        )


async def pc_stream_handler(inputs: dict) -> AsyncIterator[AgentResult]:
    """Stream handler for jiuwen_pc A2A server (SSE mode).

    Yields intermediate AgentResult chunks with WORKING status as the
    agent produces output, then a final COMPLETED/FAILED result.
    """
    config = get_config()
    agent = JiuwenPCAgent(config=config, session_id=inputs.get("conversation_id", "a2a_pc"))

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
                    artifacts=[Artifact(artifactId="pc_chunk", parts=[Part(text=content)])],
                )

        elif chunk_type == "done":
            response = chunk.get("response", "")
            yield AgentResult(
                status=TaskStatus.COMPLETED,
                artifacts=[Artifact(artifactId="pc_result", parts=[Part(text=response)])],
            )

        elif chunk_type == "error":
            error_msg = chunk.get("message", "Unknown error")
            yield AgentResult(
                status=TaskStatus.FAILED,
                artifacts=[Artifact(artifactId="error", parts=[Part(text=error_msg)])],
            )


def create_pc_a2a_server() -> A2AServer:
    """Create A2A server for jiuwen_pc with both invoke and stream handlers."""
    config = get_config()

    server = A2AServer(
        agent_card=PC_AGENT_CARD,
        adapter_id="jiuwen-pc-a2a",
        invoke_handler=pc_invoke_handler,
        stream_handler=pc_stream_handler,
        interface_url=f"http://127.0.0.1:{config.pc_port}/a2a/jsonrpc/",
        protocol_binding="JSONRPC",
        rpc_url="/a2a/jsonrpc/",
    )

    logger.info(f"jiuwen_pc A2A server created, port={config.pc_port}")
    return server


async def run_server():
    """Run the jiuwen_pc A2A server.

    Under the python backend, ``A2AServer.start`` is blocking (uvicorn serve),
    so ``await start`` never returns until shutdown. Under the rust backend,
    ``start`` is non-blocking (spawns the axum serve on a tokio task and returns
    immediately) — so we must hold the event loop open afterwards, else
    ``asyncio.run`` finishes and the process exits before the server can serve.
    We block on a never-set ``Event`` and gracefully ``server.stop()`` on
    SIGINT/SIGTERM (stop.sh sends SIGTERM).
    """
    config = get_config()
    server = create_pc_a2a_server()
    await server.start(host="0.0.0.0", port=config.pc_port)

    stop_event = asyncio.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        try:
            loop.add_signal_handler(sig, stop_event.set)
        except (NotImplementedError, RuntimeError):
            # add_signal_handler isn't available on all platforms/loops; fall
            # back to default signal handling (Ctrl+C / kill still terminate).
            pass
    await stop_event.wait()
    logger.info("jiuwen_pc A2A server received shutdown signal, stopping...")
    await server.stop()


def main():
    """CLI entry point."""
    logging.basicConfig(level=logging.INFO)
    asyncio.run(run_server())


if __name__ == "__main__":
    main()