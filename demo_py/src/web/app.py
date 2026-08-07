"""
Web UI server for Hupii Agent.

Unified WebSocket gateway with req/res + event protocol.
Supports multiple agent types (jiuwen_sa, jiuwen_nav, jiuwen_pc).
"""

import asyncio
import json
import logging
import os
from datetime import datetime
from pathlib import Path
from typing import Dict, Optional

import httpx

from fastapi import FastAPI, WebSocket, WebSocketDisconnect
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import HTMLResponse, FileResponse
from pydantic import BaseModel

from src.config import ModelConfig, get_config
from src.jiuwen_nav import create_jiuwen_nav_agent
from src.jiuwen_pc import create_jiuwen_pc_agent
from src.web.session_store import SessionStore

logger = logging.getLogger(__name__)

STATIC_DIR = Path(__file__).parent / "static"

app = FastAPI(title="Hupii Agent", version="0.2.0")


def _configure_logging(level_name: str) -> None:
    """Configure app-level logging from config (JIUWEN_LOG_LEVEL / config.yaml log_level).

    Dev=DEBUG surfaces step-level traces (tool calls, chunk parsing, event
    forwarding, branching). Prod=INFO/WARNING quiets them. Debug log calls
    stay in the code; only this level toggles.
    """
    level = getattr(logging, str(level_name).upper(), logging.INFO)
    fmt = "%(asctime)s | %(name)s | %(levelname)s | %(message)s"
    # Configure root with a single handler. App loggers (src.*, __main__)
    # propagate to root — do NOT add their own handlers, or every record is
    # emitted twice (once by the app logger's handler, once by root's).
    logging.basicConfig(level=level, format=fmt, force=True)
    # App logger level: keep in sync with root so dev traces (src.*) are
    # emitted at DEBUG when requested. propagate stays True (default).
    logging.getLogger("src").setLevel(level)


app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_methods=["*"],
    allow_headers=["*"],
)

# Request models (REST API)
class ConfigRequest(BaseModel):
    base_url: Optional[str] = None
    api_key: Optional[str] = None
    model: Optional[str] = None
    system_prompt: Optional[str] = None
    max_iterations: Optional[int] = None

class SessionDataRequest(BaseModel):
    session_id: str
    agent_type: str
    messages: list = []
    streamChunks: list = []
    message_count: int = 0
    created_at: Optional[str] = None
    updated_at: Optional[str] = None

# Agent type registry
AGENT_TYPES = ["jiuwen_sa", "jiuwen_nav", "jiuwen_pc"]

VALID_CONTEXT_RESTORE_MODES = ["none", "persistence", "session_store"]

def _create_agent(agent_type: str, session_id: str, config: ModelConfig):
    """Create an agent instance based on agent_type."""
    if agent_type == "jiuwen_sa":
        # jiuwen_sa is async, handled separately via the standalone SA service
        return None
    elif agent_type == "jiuwen_nav":
        return create_jiuwen_nav_agent(config=config, session_id=session_id)
    elif agent_type == "jiuwen_pc":
        return create_jiuwen_pc_agent(config=config, session_id=session_id)
    return None


# --- Context restoration helpers ---


@app.on_event("startup")
async def _init_context_restore():
    """Initialize context restoration on service startup.

    For persistence mode: configure openjiuwen Runner with SQLite PersistenceCheckpointer.
    """
    config = get_config()
    _configure_logging(config.log_level)
    mode = config.context_restore_mode

    if mode not in VALID_CONTEXT_RESTORE_MODES:
        logger.warning(f"Invalid context_restore_mode '{mode}', falling back to 'none'")
        return

    if mode == "persistence":
        try:
            from openjiuwen.core.runner import Runner
            from openjiuwen.core.runner.runner_config import RunnerConfig
            from openjiuwen.core.session.checkpointer.checkpointer import CheckpointerConfig

            db_path = config.checkpointer_db_path
            runner_config = RunnerConfig(
                distributed_mode=False,
                checkpointer_config=CheckpointerConfig(
                    type="persistence",
                    conf={"db_type": "sqlite", "db_path": db_path},
                ),
            )
            Runner.set_config(runner_config)
            await Runner.start()
            logger.info(f"Initialized PersistenceCheckpointer with SQLite at {db_path}")
        except Exception as e:
            logger.error(f"Failed to initialize PersistenceCheckpointer: {e}", exc_info=True)


def _load_session_history(session_id: str) -> list:
    """Extract conversation history from SessionStore for context injection.

    Returns interleaved list of {role, content, ts} dicts sorted by timestamp.
    User messages come from SessionStore.messages, assistant responses from
    merged stream_output streamChunks.
    """
    store = SessionStore()
    data = store.load(session_id)
    if not data:
        return []

    events = []

    # User messages from messages array
    for msg in data.get("messages", []):
        if msg.get("role") == "user" and msg.get("content", "").strip():
            events.append({
                "ts": msg.get("timestamp", ""),
                "role": "user",
                "content": msg["content"],
            })

    # Assistant responses from stream_output chunks
    # Group consecutive stream_output chunks with same id (merge streaming deltas)
    current_id = None
    current_content = ""
    current_ts = ""

    for chunk in data.get("streamChunks", []):
        if chunk.get("type") != "stream_output" or not chunk.get("content"):
            continue

        chunk_id = chunk.get("id", "")
        content = chunk.get("content", "")
        ts = chunk.get("timestamp", "")

        # If chunk has same id as previous, merge content
        if chunk_id and chunk_id == current_id:
            current_content += content
        else:
            # Flush previous merged output
            if current_id and current_content.strip():
                events.append({
                    "ts": current_ts,
                    "role": "assistant",
                    "content": current_content.strip(),
                })
            current_id = chunk_id
            current_content = content
            current_ts = ts

    # Flush last accumulated output
    if current_id and current_content.strip():
        events.append({
            "ts": current_ts,
            "role": "assistant",
            "content": current_content.strip(),
        })

    # Sort by timestamp for correct interleaving
    events.sort(key=lambda e: e.get("ts", ""))
    return events


# REST API endpoints (for initial load / config management)

@app.get("/api/config")
async def api_get_config() -> Dict:
    config = get_config()
    return {
        "base_url": config.base_url,
        "model": config.model,
        "system_prompt": config.system_prompt,
        "max_iterations": config.max_iterations,
        "has_api_key": bool(config.api_key),
    }

@app.post("/api/config")
async def api_set_config(req: ConfigRequest) -> Dict:
    current = get_config()
    config = ModelConfig(
        base_url=req.base_url or current.base_url,
        api_key=req.api_key or current.api_key,
        model=req.model or current.model,
        system_prompt=req.system_prompt or current.system_prompt,
        max_iterations=req.max_iterations or current.max_iterations,
    )
    config.save()
    return {"status": "ok", "config": config.to_dict()}

@app.get("/api/sessions")
async def api_list_sessions(agent_type: Optional[str] = None) -> Dict:
    store = SessionStore()
    sessions = store.list_sessions(agent_type=agent_type)
    return {"sessions": sessions}

@app.get("/api/sessions/{session_id}")
async def api_get_session(session_id: str) -> Dict:
    store = SessionStore()
    data = store.load(session_id)
    if data is None:
        return {"status": "not_found", "session_id": session_id}
    return data

@app.put("/api/sessions/{session_id}")
async def api_save_session(session_id: str, req: SessionDataRequest) -> Dict:
    store = SessionStore()
    data = {
        "session_id": req.session_id,
        "agent_type": req.agent_type,
        "messages": req.messages,
        "streamChunks": req.streamChunks,
        "message_count": req.message_count,
        "created_at": req.created_at or datetime.now().isoformat(),
        "updated_at": datetime.now().isoformat(),
    }
    store.save(session_id, data)
    return {"status": "ok", "session_id": session_id}

@app.delete("/api/sessions/{session_id}")
async def api_delete_session(session_id: str) -> Dict:
    store = SessionStore()
    deleted = store.delete(session_id)
    return {"status": "ok" if deleted else "not_found", "session_id": session_id}

@app.get("/health")
async def health_check():
    return {"status": "ok"}


@app.get("/api/sa_info")
async def sa_info():
    """Probe the standalone jiuwen_sa service for which core it runs on.

    jiuwen_sa runs as an independent HTTP service (config.sa_url, default
    8768). Its /health returns core_backend ("python"/"rust") + model. The
    WebUI shows this as a badge so the operator knows which kernel the
    jiuwen_sa tab is driving.
    """
    sa_url = get_config().sa_url
    try:
        async with httpx.AsyncClient(timeout=3.0) as client:
            resp = await client.get(f"{sa_url}/health")
            if resp.status_code != 200:
                return {"reachable": False, "core_backend": "unknown",
                        "detail": f"sa service status {resp.status_code}"}
            data = resp.json()
            return {
                "reachable": True,
                "core_backend": data.get("core_backend", "unknown"),
                "model": data.get("model", ""),
            }
    except Exception as e:
        logger.debug("sa_info probe failed: %s", e)
        return {"reachable": False, "core_backend": "unknown", "detail": str(e)}


def _a2a_service_base_url(a2a_url: str) -> str:
    """Strip the ``/a2a/jsonrpc/`` path from a nav/pc A2A endpoint URL so we
    can hit its root ``/health`` route.

    nav_url/pc_url are configured as ``http://host:port/a2a/jsonrpc/``; the
    rust A2A server (and jiuwen_sa) mount ``GET /health`` at the root. Fall
    back to the raw URL if it doesn't look like a jsonrpc path.
    """
    idx = a2a_url.find("/a2a/jsonrpc")
    return a2a_url[:idx] if idx >= 0 else a2a_url.rstrip("/")


async def _probe_a2a_core(service: str, base_url: str) -> dict:
    """Probe a nav/pc A2A service's ``/health`` for which core it runs on.

    Mirrors ``sa_info``: the rust A2A server mounts ``GET /health`` returning
    ``{"core_backend": "python"|"rust"}`` (see server.rs). The WebUI badges
    the nav/pc tab from this so the operator sees which kernel each A2A server
    drives. Returns ``reachable: False`` + ``core_backend: "unknown"`` on any
    failure (service down, non-200, timeout).
    """
    try:
        async with httpx.AsyncClient(timeout=3.0) as client:
            resp = await client.get(f"{base_url}/health")
            if resp.status_code != 200:
                return {"reachable": False, "core_backend": "unknown",
                        "detail": f"{service} service status {resp.status_code}"}
            data = resp.json()
            return {
                "reachable": True,
                "core_backend": data.get("core_backend", "unknown"),
            }
    except Exception as e:
        logger.debug("%s_info probe failed: %s", service, e)
        return {"reachable": False, "core_backend": "unknown", "detail": str(e)}


@app.get("/api/nav_info")
async def nav_info():
    """Probe the standalone jiuwen_nav A2A service for which core it runs on."""
    base = _a2a_service_base_url(get_config().nav_url)
    return await _probe_a2a_core("nav", base)


@app.get("/api/pc_info")
async def pc_info():
    """Probe the standalone jiuwen_pc A2A service for which core it runs on."""
    base = _a2a_service_base_url(get_config().pc_url)
    return await _probe_a2a_core("pc", base)


# Static file serving

@app.get("/", response_class=HTMLResponse)
async def serve_index():
    """Serve the main chat UI."""
    index_path = STATIC_DIR / "index.html"
    if index_path.exists():
        return FileResponse(index_path)
    return HTMLResponse(content=_fallback_html())


# Mount static files (JS, CSS, images etc.) after API routes
if STATIC_DIR.exists():
    from fastapi.staticfiles import StaticFiles
    app.mount("/assets", StaticFiles(directory=STATIC_DIR / "assets"), name="assets")


# WebSocket Gateway - unified handler for all agent types

@app.websocket("/ws/gateway")
async def ws_gateway(websocket: WebSocket):
    """Unified WebSocket gateway with req/res + event protocol."""

    await websocket.accept()

    # Per-connection state
    current_agent_type = "jiuwen_sa"
    session_id = "default"
    config = get_config()
    agent = None  # Sync agent (hupii, nav, ctrl)
    current_chat_task = None  # Track running chat task for cancellation

    try:
        while True:
            data = await websocket.receive_text()
            try:
                msg = json.loads(data)
            except json.JSONDecodeError:
                await _send_error_response(websocket, "Invalid JSON", req_id=None)
                continue

            msg_type = msg.get("type", "")

            # --- Request/Response protocol ---
            if msg_type == "req":
                req_id = msg.get("id", "")
                method = msg.get("method", "")
                params = msg.get("params", {})

                # chat.send is special: respond immediately, then stream events in background
                if method == "chat.send":
                    # Acknowledge immediately
                    await websocket.send_json({
                        "type": "res",
                        "id": req_id,
                        "ok": True,
                        "payload": {"status": "sent"},
                    })
                    # Stream events in background (don't block the req/res cycle)
                    content = params.get("content", "")
                    agent_type = params.get("agent_type", current_agent_type)
                    sid = params.get("session_id", session_id)
                    logger.debug(
                        "ws_gateway chat.send: req_id=%s agent=%s session=%s msg_len=%d",
                        req_id, agent_type, sid, len(content),
                    )
                    current_chat_task = asyncio.create_task(_handle_chat_send(
                        websocket, content, sid,
                        agent_type, config, agent
                    ))
                    continue

                # chat.stop: cancel the running chat task
                if method == "chat.stop":
                    if current_chat_task and not current_chat_task.done():
                        current_chat_task.cancel()
                        try:
                            await current_chat_task
                        except asyncio.CancelledError:
                            pass
                        current_chat_task = None
                        await websocket.send_json({
                            "type": "res",
                            "id": req_id,
                            "ok": True,
                            "payload": {"status": "stopped"},
                        })
                        await websocket.send_json({
                            "type": "event",
                            "event": "chat.stopped",
                            "payload": {"message": "Generation stopped by user"},
                        })
                    else:
                        await websocket.send_json({
                            "type": "res",
                            "id": req_id,
                            "ok": True,
                            "payload": {"status": "no_task"},
                        })
                    continue

                try:
                    payload = await _handle_request(
                        websocket, method, params, req_id,
                        config, current_agent_type, session_id,
                        agent
                    )
                    # Update local state based on request
                    if method == "session.init":
                        new_session = payload.get("session_id", session_id)
                        new_agent_type = payload.get("agent_type", current_agent_type)
                        session_id = new_session
                        current_agent_type = new_agent_type

                    await websocket.send_json({
                        "type": "res",
                        "id": req_id,
                        "ok": True,
                        "payload": payload,
                    })
                except Exception as e:
                    logger.error(f"Request error: {method} - {e}")
                    await websocket.send_json({
                        "type": "res",
                        "id": req_id,
                        "ok": False,
                        "error": str(e),
                        "code": "REQUEST_ERROR",
                    })

                continue

            # --- Legacy message format fallback ---
            # Support old-style messages for backwards compatibility
            if msg_type == "init":
                session_id = msg.get("session_id", "default")
                current_agent_type = msg.get("agent_type", current_agent_type)

                # Create agent based on type
                if current_agent_type in ("jiuwen_nav", "jiuwen_pc"):
                    agent = _create_agent(current_agent_type, session_id, config)

                await websocket.send_json({
                    "type": "event",
                    "event": "connection.ack",
                    "payload": {
                        "session_id": session_id,
                        "model": config.model,
                        "base_url": config.base_url,
                        "agent_type": current_agent_type,
                    },
                })
                continue

            if msg_type == "chat":
                user_message = msg.get("message", "")
                await _handle_chat_send(
                    websocket, user_message, session_id,
                    current_agent_type, config, agent
                )
                continue

    except WebSocketDisconnect:
        logger.info("WebSocket disconnected")
    except Exception as e:
        logger.error(f"WebSocket error: {e}", exc_info=True)
        try:
            await websocket.send_json({
                "type": "event",
                "event": "chat.error",
                "payload": {"message": str(e)},
            })
        except Exception:
            pass
        await websocket.close()


async def _handle_request(
    websocket, method, params, req_id,
    config, current_agent_type, session_id,
    agent
) -> Dict:
    """Dispatch request by method name."""

    if method == "session.init":
        new_session = params.get("session_id", session_id)
        new_agent_type = params.get("agent_type", current_agent_type)

        if new_agent_type not in AGENT_TYPES:
            raise ValueError(f"Unknown agent_type: {new_agent_type}")

        return {
            "session_id": new_session,
            "agent_type": new_agent_type,
            "model": config.model,
            "base_url": config.base_url,
        }

    if method == "session.create":
        agent_type = params.get("agent_type", current_agent_type)
        timestamp = datetime.now().strftime("%Y%m%d-%H%M%S")
        new_session = params.get("session_id", f"webui-{agent_type}-{timestamp}")

        return {
            "session_id": new_session,
            "agent_type": agent_type,
        }

    if method == "session.list":
        store = SessionStore()
        sessions = store.list_sessions()
        return {"sessions": sessions}

    if method == "config.get":
        return {
            "base_url": config.base_url,
            "model": config.model,
            "system_prompt": config.system_prompt,
            "max_iterations": config.max_iterations,
            "has_api_key": bool(config.api_key),
        }

    if method == "config.set":
        new_config = ModelConfig(
            base_url=params.get("base_url", config.base_url),
            api_key=params.get("api_key", config.api_key),
            model=params.get("model", config.model),
            system_prompt=params.get("system_prompt", config.system_prompt),
            max_iterations=params.get("max_iterations", config.max_iterations),
        )
        new_config.save()
        config = new_config
        return {"status": "ok"}

    raise ValueError(f"Unknown method: {method}")


async def _handle_chat_send(
    websocket, user_message, session_id,
    agent_type, config, agent
):
    """Handle a chat message, streaming events to the client."""

    if not user_message.strip():
        await websocket.send_json({
            "type": "event",
            "event": "chat.error",
            "payload": {"message": "Empty message"},
        })
        return

    logger.debug("_handle_chat_send dispatch: agent=%s session=%s", agent_type, session_id)
    if agent_type == "jiuwen_sa":
        await _stream_jiuwen_sa(websocket, user_message, session_id, config)
    elif agent_type in ("jiuwen_nav", "jiuwen_pc"):
        await _stream_nav_pc(websocket, user_message, session_id, agent_type, config)
    else:
        await websocket.send_json({
            "type": "event",
            "event": "chat.error",
            "payload": {"message": f"Unknown agent_type: {agent_type}"},
        })


async def _stream_jiuwen_sa(websocket, user_message, session_id, config):
    """Stream jiuwen_sa (standalone python-core service) via SSE /stream.

    jiuwen_sa runs as an independent HTTP service (config.sa_url, default
    8768). The backend proxies the service's SSE stream to the WS client.
    """
    await _stream_sa_via_sse(
        websocket, user_message, session_id, config,
        base_url=config.sa_url, service_name="Python", with_history=True,
    )


async def _stream_sa_via_sse(
    websocket, user_message, session_id, config,
    base_url, service_name, with_history,
):
    """Stream chat from a standalone SA HTTP service (SSE /stream).

    Shared SSE-proxy path: POST ``{session_id, message, history?}`` to
    ``{base_url}/stream`` and forward the service's SSE events to the WS
    client. Event contract: delta, reasoning, tool_call, tool_result,
    final (with stats), error, __end__.

    ``with_history``: the sa service has no SessionStore access, so the
    backend packs conversation history into the request body (session_store
    mode). ``with_history`` is left as a parameter for any future service
    that manages its own history and would pass False.
    """
    request_body: Dict = {"session_id": session_id, "message": user_message}
    if with_history and config.context_restore_mode == "session_store":
        history = _load_session_history(session_id)
        if history:
            request_body["history"] = history

    start_time = datetime.now()
    tool_call_count = 0

    progress_task = asyncio.create_task(_send_progress_updates(websocket, "Processing"))
    logger.debug(
        "_stream_sa_via_sse enter: service=%s session=%s msg_len=%d url=%s",
        service_name, session_id, len(user_message), base_url,
    )

    try:
        timeout = httpx.Timeout(None, connect=10.0)
        async with httpx.AsyncClient(timeout=timeout) as client:
            async with client.stream("POST", f"{base_url}/stream", json=request_body) as resp:
                if resp.status_code != 200:
                    body = await resp.aread()
                    msg = body.decode("utf-8", errors="replace")
                    logger.debug(
                        "_stream_sa_via_sse non-200: service=%s status=%d body=%s",
                        service_name, resp.status_code, msg[:200],
                    )
                    await websocket.send_json({
                        "type": "event",
                        "event": "chat.error",
                        "payload": {"message": f"{service_name} SA service error {resp.status_code}: {msg}"},
                    })
                    return
                logger.debug("_stream_sa_via_sse SSE connected, streaming lines")

                async for line in resp.aiter_lines():
                    if not line.startswith("data: "):
                        continue
                    payload = line[6:].strip()
                    if not payload:
                        continue
                    if payload == '{"type":"__end__"}':
                        logger.debug("_stream_sa_via_sse SSE __end__ marker")
                        break
                    try:
                        evt = json.loads(payload)
                    except json.JSONDecodeError:
                        logger.debug("_stream_sa_via_sse skip non-JSON SSE line: %s", payload[:120])
                        continue

                    chunk_type = evt.get("type", "unknown")
                    p = evt.get("payload", {}) or {}
                    logger.debug("_stream_sa_via_sse SSE chunk: type=%s", chunk_type)

                    if chunk_type == "delta":
                        content = p.get("content", "") if isinstance(p, dict) else ""
                        if content:
                            await websocket.send_json({
                                "type": "event",
                                "event": "chat.delta",
                                "payload": {"content": content},
                            })
                    elif chunk_type == "reasoning":
                        content = p.get("content", "") if isinstance(p, dict) else ""
                        if content:
                            await websocket.send_json({
                                "type": "event",
                                "event": "chat.reasoning",
                                "payload": {"content": content},
                            })
                    elif chunk_type == "tool_call":
                        tool_call_count += 1
                        progress_task.cancel()
                        try:
                            await progress_task
                        except asyncio.CancelledError:
                            pass
                        progress_task = asyncio.create_task(_send_progress_updates(websocket, "Tool executing"))
                        logger.debug(
                            "_stream_sa_via_sse send chat.tool_call #%d id=%s name=%s",
                            tool_call_count,
                            p.get("id", "") if isinstance(p, dict) else "",
                            p.get("name", "") if isinstance(p, dict) else "",
                        )
                        await websocket.send_json({
                            "type": "event",
                            "event": "chat.tool_call",
                            "payload": {
                                "id": p.get("id", "") if isinstance(p, dict) else "",
                                "name": p.get("name", "") if isinstance(p, dict) else "",
                                "arguments": p.get("arguments", {}) if isinstance(p, dict) else {},
                                "is_remote": p.get("is_remote", False) if isinstance(p, dict) else False,
                            },
                        })
                    elif chunk_type == "tool_result":
                        logger.debug(
                            "_stream_sa_via_sse send chat.tool_result: call_id=%s name=%s",
                            p.get("tool_call_id", "") if isinstance(p, dict) else "",
                            p.get("name", "") if isinstance(p, dict) else "",
                        )
                        await websocket.send_json({
                            "type": "event",
                            "event": "chat.tool_result",
                            "payload": {
                                "tool_call_id": p.get("tool_call_id", "") if isinstance(p, dict) else "",
                                "name": p.get("name", "") if isinstance(p, dict) else "",
                                "result": p.get("result", "") if isinstance(p, dict) else "",
                                "success": p.get("success", True) if isinstance(p, dict) else True,
                            },
                        })
                    elif chunk_type == "final":
                        elapsed = (datetime.now() - start_time).total_seconds()
                        response = p.get("response", "") if isinstance(p, dict) else ""
                        stats = p.get("stats", {}) if isinstance(p, dict) else {}
                        logger.debug(
                            "_stream_sa_via_sse send chat.final: tool_calls=%d elapsed=%.1fs",
                            stats.get("tool_calls", tool_call_count) if isinstance(stats, dict) else tool_call_count,
                            elapsed,
                        )
                        await websocket.send_json({
                            "type": "event",
                            "event": "chat.final",
                            "payload": {
                                "response": response,
                                "iterations": 1,
                                "stats": {
                                    "model_calls": stats.get("model_calls", 0) if isinstance(stats, dict) else 0,
                                    "tool_calls": stats.get("tool_calls", tool_call_count) if isinstance(stats, dict) else tool_call_count,
                                    "elapsed_seconds": round(elapsed, 1),
                                    "input_tokens": stats.get("input_tokens", 0) if isinstance(stats, dict) else 0,
                                    "output_tokens": stats.get("output_tokens", 0) if isinstance(stats, dict) else 0,
                                    "total_tokens": stats.get("total_tokens", 0) if isinstance(stats, dict) else 0,
                                },
                            },
                        })
                        break
                    elif chunk_type == "error":
                        err_msg = p.get("output", "") if isinstance(p, dict) else str(p)
                        logger.debug("_stream_sa_via_sse send chat.error: %s", err_msg)
                        await websocket.send_json({
                            "type": "event",
                            "event": "chat.error",
                            "payload": {"message": err_msg or "Unknown error"},
                        })
                        break
    except httpx.ConnectError as e:
        await websocket.send_json({
            "type": "event",
            "event": "chat.error",
            "payload": {
                "message": (
                    f"Cannot connect to {service_name} SA service at {base_url}: {e}. "
                    "Start it with: python -m src.jiuwen_sa.server"
                ),
            },
        })
    except asyncio.CancelledError:
        logger.info("SA-%s stream cancelled by user", service_name)
    except Exception as e:
        logger.error("SA-%s stream error: %s", service_name, e, exc_info=True)
        await websocket.send_json({
            "type": "event",
            "event": "chat.error",
            "payload": {"message": str(e)},
        })
    finally:
        progress_task.cancel()
        try:
            await progress_task
        except asyncio.CancelledError:
            pass


async def _stream_nav_pc(websocket, user_message, session_id, agent_type, config):
    """Stream jiuwen_nav or jiuwen_pc agent response via agent.stream()."""
    agent = _create_agent(agent_type, session_id, config)
    await agent.initialize()

    # Inject history from SessionStore on first call (session_store mode only)
    if config.context_restore_mode == "session_store":
        history = _load_session_history(session_id)
        if history:
            await agent.inject_history(history)

    start_time = datetime.now()
    tool_call_count = 0

    progress_task = asyncio.create_task(
        _send_progress_updates(
            websocket,
            "Navigating" if agent_type == "jiuwen_nav" else "Processing"
        )
    )
    logger.debug("_stream_nav_pc enter: agent=%s session=%s msg_len=%d", agent_type, session_id, len(user_message))

    try:
        async for chunk in agent.stream(user_message):
            chunk_type = chunk.get("type", "unknown")

            if chunk_type == "stream":
                progress_task.cancel()
                try:
                    await progress_task
                except asyncio.CancelledError:
                    pass
                await websocket.send_json({
                    "type": "event",
                    "event": "chat.delta",
                    "payload": {"content": chunk.get("content", "")},
                })

            elif chunk_type == "reasoning":
                progress_task.cancel()
                try:
                    await progress_task
                except asyncio.CancelledError:
                    pass
                await websocket.send_json({
                    "type": "event",
                    "event": "chat.reasoning",
                    "payload": {"content": chunk.get("content", "")},
                })

            elif chunk_type == "tool_call":
                # Forward every tool_call as-is — if the model emits the same
                # call twice, that's real behavior and we surface it truthfully
                # (both as a card and in the stats counter), no suppression.
                tool_name = chunk.get("name", "")
                tool_id = chunk.get("id", "")
                tool_call_count += 1
                progress_task.cancel()
                try:
                    await progress_task
                except asyncio.CancelledError:
                    pass
                progress_msg = "Tool executing"
                progress_task = asyncio.create_task(_send_progress_updates(websocket, progress_msg))
                logger.debug(
                    "_stream_nav_pc send chat.tool_call #%d id=%s name=%s",
                    tool_call_count, tool_id, tool_name,
                )
                await websocket.send_json({
                    "type": "event",
                    "event": "chat.tool_call",
                    "payload": {
                        "id": tool_id,
                        "name": tool_name,
                        "arguments": chunk.get("arguments", {}),
                    },
                })

            elif chunk_type == "tool_result":
                result_id = chunk.get("tool_call_id", "")
                logger.debug(
                    "_stream_nav_pc send chat.tool_result: call_id=%s name=%s",
                    result_id, chunk.get("name", ""),
                )
                await websocket.send_json({
                    "type": "event",
                    "event": "chat.tool_result",
                    "payload": {
                        "tool_call_id": result_id,
                        "name": chunk.get("name", ""),
                        "result": chunk.get("result", ""),
                        "success": True,
                    },
                })

            elif chunk_type == "done":
                progress_task.cancel()
                try:
                    await progress_task
                except asyncio.CancelledError:
                    pass
                elapsed = (datetime.now() - start_time).total_seconds()
                stats = agent.get_stats()
                logger.debug(
                    "_stream_nav_pc send chat.final: tool_calls=%d elapsed=%.1fs",
                    tool_call_count, elapsed,
                )
                await websocket.send_json({
                    "type": "event",
                    "event": "chat.final",
                    "payload": {
                        "response": chunk.get("response", ""),
                        "stats": {
                            "model_calls": stats.get("model_calls", 0),
                            "tool_calls": tool_call_count,
                            "elapsed_seconds": round(elapsed, 1),
                            "input_tokens": stats.get("input_tokens", 0),
                            "output_tokens": stats.get("output_tokens", 0),
                            "total_tokens": stats.get("total_tokens", 0),
                        },
                    },
                })
                break

            elif chunk_type == "error":
                progress_task.cancel()
                try:
                    await progress_task
                except asyncio.CancelledError:
                    pass
                logger.debug("_stream_nav_pc send chat.error: %s", chunk.get("message", ""))
                await websocket.send_json({
                    "type": "event",
                    "event": "chat.error",
                    "payload": {"message": chunk.get("message", "Unknown error")},
                })
                break

    except asyncio.CancelledError:
        logger.info(f"{agent_type} stream cancelled by user")
    except Exception as e:
        logger.error(f"{agent_type} error: {e}", exc_info=True)
        await websocket.send_json({
            "type": "event",
            "event": "chat.error",
            "payload": {"message": str(e)},
        })
    finally:
        progress_task.cancel()
        try:
            await progress_task
        except asyncio.CancelledError:
            pass


async def _send_progress_updates(websocket: WebSocket, base_message: str):
    """Send periodic progress updates while waiting."""
    dots = 0
    while True:
        await asyncio.sleep(2.0)
        dots = (dots + 1) % 4
        try:
            await websocket.send_json({
                "type": "event",
                "event": "chat.progress",
                "payload": {"content": base_message + "." * dots},
            })
        except Exception:
            break


async def _send_error_response(websocket, message, req_id=None):
    """Send error response."""
    if req_id:
        await websocket.send_json({
            "type": "res",
            "id": req_id,
            "ok": False,
            "error": message,
            "code": "INVALID_REQUEST",
        })
    else:
        await websocket.send_json({
            "type": "event",
            "event": "chat.error",
            "payload": {"message": message},
        })


def _fallback_html() -> str:
    return """
<!DOCTYPE html>
<html>
<head>
    <title>Hupii Agent</title>
    <style>
        body { font-family: system-ui; max-width: 800px; margin: 40px auto; padding: 20px; text-align: center; }
        h1 { color: #d97706; }
        p { color: #888; }
    </style>
</head>
<body>
    <h1>Hupii Agent</h1>
    <p>WebUI not built. Run <code>cd src/web/webui && npm install && npm run build</code> first.</p>
</body>
</html>
"""


def main():
    import uvicorn
    # JIUWEN_PORT/HOST preferred; HUPII_PORT/HOST kept as backward-compat fallback.
    port = int(os.getenv("JIUWEN_PORT") or os.getenv("HUPII_PORT", "8765"))
    host = os.getenv("JIUWEN_HOST") or os.getenv("HUPII_HOST", "0.0.0.0")

    print(f"Starting Jiuwen Agents Web UI at http://{host}:{port}")
    print(f"Configuration loaded from ~/.jiuwen_agents/config.yaml")

    uvicorn.run(app, host=host, port=port, reload=False)


if __name__ == "__main__":
    main()
