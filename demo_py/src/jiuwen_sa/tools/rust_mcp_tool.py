"""Rust-backed MCP tool — routes stdio + streamable_http MCP through the Rust
core (`openjiuwenrust._rust.PyMcpClient` → `build_client` → rmcp), used when
`jiuwen_sa` runs on the rust kernel backend.

This is the rust-backend counterpart of `ephemeral_stdio_mcp_tool.py` /
`ephemeral_http_mcp_tool.py` (which use the Python `mcp` SDK). Both transports
(stdio + streamable_http) share one wrapper here because the Rust
`build_client` factory already dispatches on `McpServerConfig.client_type`.

Lifecycle — persistent session (NOT ephemeral-per-invoke):
  `create_rust_mcp_tools` builds one `PyMcpClient` per server, calls
  `connect` + `list_tools` once, then creates one `RustMcpTool` per exposed
  MCP tool — all sharing the same `PyMcpClient` (one persistent rmcp
  `RunningService` per server, like jiuwen_sa_java's `CLIENT_POOL`).
  `invoke` calls the shared client's sync `call_tool`. The rmcp session lives
  on `pyo3_asyncio::tokio::get_runtime()`; streamable_http auto-reconnects on
  dead SSE sessions (see `streamable_http_client.rs`).

Why `PyMcpClient` methods are sync (not awaitables):
  The rust ReAct loop calls `CallbackTool::invoke` → python `_rust_invoke` →
  `_run_maybe_async` runs our `async invoke` on a fresh event loop in a worker
  thread. A `future_into_py` awaitable would be bound to the main loop's
  TaskLocals and could not resolve from that worker-thread loop. Sync methods
  (`PyMcpClient.call_tool` internally does `get_runtime().block_on(...)`) work
  from any thread. See `openjiuwen-py/src/mcp.rs` for the full rationale.

Only imported when `AGENT_CORE_BACKEND == "rust"` (guarded by
`mcp_tools.create_mcp_tools` dispatch), so all `openjiuwenrust.*` imports are
safe — the rust extension is built/installed under that backend. NOTE: imports
must come from `openjiuwenrust.*` (the rust shell tree + `_rust` PyO3 module),
NOT `openjiuwen.*` — under the rust backend, `Runner.resource_mgr.add_tool`
expects a rust `ToolCard` (PyO3 `PyToolCard`); a python-core `ToolCard` (from
the separately-installed `openjiuwen` package) would fail with
"'ToolCard' object cannot be converted to 'ToolCard'".
"""
from __future__ import annotations

import asyncio
import json
import logging
import os
import shutil
from typing import Any

from openjiuwenrust.core.foundation.tool import Tool, ToolCard
# The pyclass is `#[pyclass(name = "McpClient")]` (struct `PyMcpClient`), so the
# Python-visible name is `McpClient`, not `PyMcpClient`.
from openjiuwenrust._rust import McpClient as PyMcpClient

logger = logging.getLogger(__name__)

# Cap cold-connect per server. Broken npx packages (e.g. pdf on Node 18) used
# to hold asyncio.gather for ~80s+ with connect(1, 180). First-request latency
# is dominated by the slowest server in the fan-out.
# Hardcoded — sa-only rust-path tuning; not user-facing via config.yaml (nav/pc
# have no equivalent and these are one-shot cold-start knobs, not runtime).
_CONNECT_TIMEOUT_S = 45.0
# retry_times=0 → one attempt only (ENOENT / hung init must not double-pay).
_CONNECT_RETRY_TIMES = 0


# ── Process-wide client pool ──────────────────────────────────────────────
# Cache of (PyMcpClient, cards) keyed by server_name. The PyMcpClient holds a
# persistent rmcp session (RunningService on pyo3_asyncio's tokio runtime) that
# survives across jiuwen_sa sessions — so the 2nd, 3rd, ... agent request reuses
# the already-connected client instead of re-connecting all 14 servers (which
# takes 5-8 min cold: npx stdio cold start + modelscope streamable_http). This
# mirrors jiuwen_sa_java's CLIENT_POOL. The session auto-reconnects on dead SSE
# (see streamable_http_client.rs), so a cached client stays valid even after
# modelscope idle-expiry.
#
# Cards are cached too so list_tools (a round-trip) only runs once per server
# per process; the tool cards (name/description/input_params) are static for a
# server's lifetime. Each RustMcpTool still gets a fresh ToolCard instance
# (server-prefixed id must be unique per agent registration) but built from the
# cached card data.
_POOL_LOCK = asyncio.Lock()
_CLIENT_POOL: dict[str, tuple[PyMcpClient, list[dict[str, Any]]]] = {}


def _build_mcp_server_config(server_name: str, server_cfg: dict[str, Any]) -> str:
    """Build a Rust `McpServerConfig` JSON string from a python server config.

    Two shapes (mirroring `config.py._expand_servers`):
      - streamable_http: `{transport: "streamable_http", url}` →
        client_type="streamable_http", params={url}.
      - stdio: `{command, args, env?, cwd?}` →
        client_type="stdio", params={command, args, env?, cwd?}.

    The Rust `build_client` dispatches on `client_type`:
      "stdio" → StdioMcpClient, "streamable_http" → StreamableHttpMcpClient.
    """
    transport = server_cfg.get("transport")
    url = server_cfg.get("url")
    if transport or url:
        # HTTP-transport server. url is required.
        if not url:
            raise ValueError(f"MCP server '{server_name}': transport set but missing url")
        ct = transport or "streamable_http"
        config = {
            "server_id": server_name,
            "server_name": server_name,
            "server_path": url,
            "client_type": ct,
            "params": {"url": url},
        }
        return json.dumps(config)

    # stdio server. command + args required.
    command = server_cfg.get("command")
    args = server_cfg.get("args")
    if not command or not isinstance(args, list):
        raise ValueError(
            f"MCP server '{server_name}': stdio needs params.command + params.args (list)"
        )
    params: dict[str, Any] = {
        "command": str(command).strip(),
        "args": list(args),
    }
    if isinstance(server_cfg.get("env"), dict) and server_cfg["env"]:
        params["env"] = {
            str(k): str(v)
            for k, v in server_cfg["env"].items()
            if k is not None and v is not None
        }
    if isinstance(server_cfg.get("cwd"), str) and server_cfg["cwd"].strip():
        params["cwd"] = server_cfg["cwd"].strip()
    config = {
        "server_id": server_name,
        "server_name": server_name,
        "server_path": str(command).strip(),
        "client_type": "stdio",
        "params": params,
    }
    return json.dumps(config)


class RustMcpTool(Tool):
    """One Rust-backed MCP tool. Holds a shared `PyMcpClient` (persistent
    session); `invoke` calls the client's sync `call_tool` and returns
    `{"result": text}` (matching `EphemeralStdioMcpTool`'s return shape, so
    the rust and python backends present identical tool_result to the LLM)."""

    def __init__(self, card: ToolCard, client: PyMcpClient) -> None:
        super().__init__(card)
        self._client = client

    async def stream(self, inputs: Any, **kwargs: Any):
        # Streaming not supported for MCP tools (rmcp calls are request/response).
        # Raise a plain exception — `_rust_invoke` (base.py) catches all
        # exceptions and surfaces them as {"success": False, "error": ...} to
        # the rust CallbackTool, which wraps as ToolExecutionError. (We don't
        # use build_error here because the rust-shell has no errors.py; a plain
        # raise is sufficient and is what _rust_invoke normalizes.)
        raise RuntimeError(
            f"streaming not supported for MCP tool '{self._card.name}'"
        )

    async def invoke(self, inputs: Any, **kwargs: Any) -> dict[str, Any]:
        arguments = inputs if isinstance(inputs, dict) else {}
        args_json = json.dumps(arguments)
        try:
            # Sync call — PyMcpClient.call_tool internally does
            # get_runtime().block_on(client.call_tool(...)). Safe from the
            # worker-thread loop _rust_invoke runs us on.
            raw = self._client.call_tool(self._card.name, args_json, -1.0)
        except Exception as e:
            # _rust_invoke catches this and returns {"success": False, "error":
            # ...} → rust CallbackTool wraps as ToolExecutionError. Re-raise
            # with context rather than swallowing.
            raise RuntimeError(
                f"MCP call_tool '{self._card.name}' failed: {e}"
            ) from e
        # raw is a JSON-encoded McpToolResult (untagged Text(String)|Other(String)
        # → a plain JSON string). json.loads yields the text content.
        text = ""
        if raw:
            try:
                text = json.loads(raw)
                if not isinstance(text, str):
                    text = str(text)
            except (json.JSONDecodeError, TypeError):
                text = raw
        logger.info("[RustMcp] tool=%s done", self._card.name)
        return {"result": text}


def _stdio_command_missing(server_cfg: dict[str, Any]) -> str | None:
    """If this is a stdio server whose command is not on PATH, return the
    command name; else None. Skips a useless Rust spawn+retry for missing
    binaries (mcp-server-git / fetch / sqlite / time, etc.)."""
    if server_cfg.get("transport") or server_cfg.get("url"):
        return None
    command = server_cfg.get("command")
    if not command or not isinstance(command, str):
        return None
    cmd = command.strip()
    if not cmd:
        return None
    # Absolute / relative path: existence check; bare name: PATH lookup.
    if "/" in cmd:
        if os.path.isfile(cmd) and os.access(cmd, os.X_OK):
            return None
        return cmd
    if shutil.which(cmd) is None:
        return cmd
    return None


def _connect_and_list_sync(client: PyMcpClient, server_name: str) -> list[dict[str, Any]]:
    """Sync helper: connect + list_tools. Runs in a worker thread (via
    asyncio.to_thread) so the main asyncio loop isn't blocked — PyMcpClient's
    methods do get_runtime().block_on(...) which is a sync blocking call."""
    if not client.connect(_CONNECT_RETRY_TIMES, float(_CONNECT_TIMEOUT_S)):
        raise RuntimeError(f"MCP server '{server_name}': connect failed")
    tools_json = client.list_tools(-1.0)
    cards = json.loads(tools_json) if tools_json else []
    logger.info("[RustMcp] server='%s' connected, tools=%d", server_name, len(cards))
    return cards


async def create_rust_mcp_tools(server_name: str, server_cfg: dict[str, Any]) -> list[Tool]:
    """Build (or reuse) one `PyMcpClient` for the server, connect + list_tools
    once, then create one `RustMcpTool` per exposed MCP tool — all sharing the
    client (one persistent rmcp session per server).

    Process-wide pool: the connected client + card list are cached keyed by
    server_name, so the 2nd+ agent request reuses them (no re-connect). The
    connect/list_tools sync calls run in a worker thread (asyncio.to_thread)
    so they don't block the main asyncio loop — and multiple servers connect
    concurrently when the caller fans out with asyncio.gather.

    Raises on failure (caller — `create_mcp_tools` — skips the server with a
    warning)."""
    # Fast path: reuse cached client + cards (no I/O, no blocking).
    async with _POOL_LOCK:
        cached = _CLIENT_POOL.get(server_name)
    if cached is not None:
        client, cards = cached
        logger.debug("[RustMcp] server='%s' reusing pooled client", server_name)
    else:
        missing = _stdio_command_missing(server_cfg)
        if missing is not None:
            raise RuntimeError(
                f"MCP server '{server_name}': command '{missing}' not found on PATH "
                f"(skipping without spawn)"
            )
        # Cold path: build + connect + list_tools. Run the sync PyMcpClient
        # calls in a worker thread so the asyncio loop stays responsive.
        # asyncio.wait_for caps wall time so a hung npx init cannot dominate
        # the parallel fan-out (timeout is ignored inside Rust stdio today).
        config_json = _build_mcp_server_config(server_name, server_cfg)
        client = PyMcpClient(config_json)
        try:
            cards = await asyncio.wait_for(
                asyncio.to_thread(_connect_and_list_sync, client, server_name),
                timeout=_CONNECT_TIMEOUT_S,
            )
        except asyncio.TimeoutError as e:
            raise RuntimeError(
                f"MCP server '{server_name}': connect timed out after "
                f"{_CONNECT_TIMEOUT_S:.0f}s"
            ) from e
        async with _POOL_LOCK:
            _CLIENT_POOL[server_name] = (client, cards)

    tools: list[Tool] = []
    for c in cards:
        original_name = c.get("name") or ""
        if not original_name:
            continue
        # McpToolCard serializes input_params as "inputParams" (camelCase, to
        # match Java's ToolCard.inputParams). Python ToolCard wants
        # input_params (snake_case).
        card = ToolCard(
            id=f"{server_name}_{original_name}",
            name=original_name,
            description=c.get("description") or "",
            input_params=c.get("inputParams") or c.get("input_params") or {},
        )
        tools.append(RustMcpTool(card=card, client=client))
    return tools
