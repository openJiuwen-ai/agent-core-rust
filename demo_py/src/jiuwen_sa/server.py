"""jiuwen_sa standalone HTTP service (SSE /stream + /health).

Exposes the rust/python-core SA agent over HTTP so the backend (web/app.py)
can call it remotely instead of in-process. The backend POSTs
``{session_id, message, history?}`` to ``/stream`` and consumes an SSE
event stream with the contract:

    delta / reasoning / tool_call / tool_result / final / error / __end__

so the backend's WS event mapping is a straight passthrough.

Launch: ``python -m src.jiuwen_sa.server`` (port from config.sa_port, env
``HUPII_SA_PORT`` overrides).
"""

import json
import logging
import os
from datetime import datetime
from pathlib import Path
from typing import AsyncIterator, Dict, List

from fastapi import FastAPI, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import JSONResponse, StreamingResponse

from src.config import get_config
from src.jiuwen_sa import create_jiuwen_sa_agent

logger = logging.getLogger(__name__)

app = FastAPI(title="jiuwen_sa", version="0.1.0")

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_methods=["*"],
    allow_headers=["*"],
)


def _configure_logging(level_name: str) -> None:
    """Configure app-level logging from config (mirrors backend web/app.py)."""
    level = getattr(logging, str(level_name).upper(), logging.INFO)
    fmt = "%(asctime)s | %(name)s | %(levelname)s | %(message)s"
    logging.basicConfig(level=level, format=fmt, force=True)
    logging.getLogger("src").setLevel(level)


@app.on_event("startup")
async def _init_context_restore():
    """Initialize Runner checkpointer (persistence mode) - mirrors backend
    web/app.py._init_context_restore.

    Uses a SEPARATE sqlite db (sa_checkpointer.db) so the sa service and the
    backend process don't contend on the same checkpointer.db. The rust-core
    SA agent reuses the python openjiuwen Runner singleton (the same one the
    backend initializes when sa runs in-process), so this init is required for
    persistence mode to restore cross-restart history.

    Also prewarms MCP clients into the process-wide pool so the first /stream
    does not pay cold connect latency (npx + remote MCP was ~80s+).
    """
    config = get_config()
    _configure_logging(config.log_level)
    mode = config.context_restore_mode
    if mode not in ("persistence", "session_store", "none"):
        logger.warning("Invalid context_restore_mode '%s', falling back to 'none'", mode)
        mode = "none"
    if mode == "persistence":
        try:
            from openjiuwen.core.runner import Runner
            from openjiuwen.core.runner.runner_config import RunnerConfig
            from openjiuwen.core.session.checkpointer.checkpointer import CheckpointerConfig

            # Dedicated db - two processes writing the same SQLite race.
            sa_db = str(Path.home() / ".jiuwen_agents" / "sa_checkpointer.db")
            runner_config = RunnerConfig(
                distributed_mode=False,
                checkpointer_config=CheckpointerConfig(
                    type="persistence",
                    conf={"db_type": "sqlite", "db_path": sa_db},
                ),
            )
            Runner.set_config(runner_config)
            await Runner.start()
            logger.info("Initialized PersistenceCheckpointer with SQLite at %s", sa_db)
        except Exception as e:
            logger.error("Failed to initialize PersistenceCheckpointer: %s", e, exc_info=True)
    else:
        logger.info("context_restore_mode=%s, no checkpointer init needed", mode)

    # Prewarm MCP (fills rust_mcp_tool._CLIENT_POOL). Failures are skipped
    # inside create_mcp_tools — never block service start fatally.
    try:
        from src.jiuwen_sa.tools.mcp_tools import create_mcp_tools

        servers = config.mcp_servers("sa")
        if servers:
            import time as _time

            t0 = _time.monotonic()
            tools = await create_mcp_tools(servers)
            logger.info(
                "MCP prewarm done: %d tools from %d servers in %.1fs",
                len(tools),
                len(servers),
                _time.monotonic() - t0,
            )
        else:
            logger.info("MCP prewarm skipped: no mcp.sa.servers configured")
    except Exception as e:
        logger.warning("MCP prewarm failed (non-fatal): %s", e, exc_info=True)


@app.get("/health")
async def health():
    """Report which core this sa service runs on (probed by backend
    /api/sa_info)."""
    cfg = get_config()
    return {"core_backend": cfg.agent_core_backend, "model": cfg.model}


def _sse(event: dict) -> bytes:
    """Serialize one SSE data line: ``data: {json}\\n\\n``."""
    return f"data: {json.dumps(event, ensure_ascii=False)}\n\n".encode("utf-8")


@app.post("/stream")
async def stream(request: Request):
    """Stream SA agent response as SSE.

    Request body: ``{"session_id": str, "message": str, "history": list}``.
    ``history`` (optional, session_store mode) is the conversation history the
    backend extracted from SessionStore; injected into the agent before stream
    so context restores across the process boundary.
    """
    body = await request.json()
    session_id = body.get("session_id", "default")
    message = body.get("message", "")
    history: List[Dict] = body.get("history") or []

    async def event_gen() -> AsyncIterator[bytes]:
        start_time = datetime.now()
        logger.info("sa /stream: session=%s msg_len=%d history=%d", session_id, len(message), len(history))
        try:
            agent = await create_jiuwen_sa_agent(session_id=session_id)

            # Inject history (session_store mode) - backend loaded it, we apply it.
            if history:
                await agent.inject_history(history)

            async for chunk in agent.stream(message):
                ctype = chunk.get("type", "")

                if ctype == "stream":
                    yield _sse({"type": "delta", "payload": {"content": chunk.get("content", "")}})

                elif ctype == "reasoning":
                    yield _sse({"type": "reasoning", "payload": {"content": chunk.get("content", "")}})

                elif ctype == "tool_call":
                    name = chunk.get("name", "")
                    yield _sse({
                        "type": "tool_call",
                        "payload": {
                            "id": chunk.get("id", ""),
                            "name": name,
                            "arguments": chunk.get("arguments", {}),
                            "is_remote": name.startswith("call_jiuwen_"),
                        },
                    })

                elif ctype == "tool_result":
                    yield _sse({
                        "type": "tool_result",
                        "payload": {
                            "tool_call_id": chunk.get("tool_call_id", ""),
                            "name": chunk.get("name", ""),
                            "result": chunk.get("result", ""),
                            "success": True,
                        },
                    })

                elif ctype == "done":
                    elapsed = (datetime.now() - start_time).total_seconds()
                    stats = agent.get_stats()
                    yield _sse({
                        "type": "final",
                        "payload": {
                            "response": chunk.get("response", ""),
                            "stats": {
                                "model_calls": stats.get("model_calls", 0),
                                "tool_calls": stats.get("tool_calls", 0),
                                "elapsed_seconds": round(elapsed, 1),
                                "input_tokens": stats.get("input_tokens", 0),
                                "output_tokens": stats.get("output_tokens", 0),
                                "total_tokens": stats.get("total_tokens", 0),
                            },
                        },
                    })

                elif ctype == "error":
                    yield _sse({"type": "error", "payload": {"output": chunk.get("message", "Unknown error")}})

        except Exception as e:
            logger.error("sa /stream error: %s", e, exc_info=True)
            yield _sse({"type": "error", "payload": {"output": str(e)}})

        # End-of-stream marker (matches jiuwen_sa_java contract).
        yield _sse({"type": "__end__"})

    return StreamingResponse(event_gen(), media_type="text/event-stream")


def main():
    """CLI entry point."""
    import uvicorn

    config = get_config()
    # JIUWEN_SA_PORT/HOST preferred; HUPII_SA_PORT/HOST kept as backward-compat fallback.
    port = int(os.getenv("JIUWEN_SA_PORT") or os.getenv("HUPII_SA_PORT", str(config.sa_port)))
    host = os.getenv("JIUWEN_SA_HOST") or os.getenv("HUPII_SA_HOST", "0.0.0.0")

    print(f"Starting jiuwen_sa service at http://{host}:{port}")
    print(f"core backend: {config.agent_core_backend} | model: {config.model}")
    print("Configuration loaded from ~/.jiuwen_agents/config.yaml")

    uvicorn.run(app, host=host, port=port, reload=False)


if __name__ == "__main__":
    main()
