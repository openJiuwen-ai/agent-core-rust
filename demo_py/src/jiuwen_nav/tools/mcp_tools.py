# Copyright (c) Huawei Technologies Co., Ltd. 2025. All rights reserved.
"""Standard official MCP tools for jiuwen_nav — backend-dispatched.

When jiuwen_nav runs on the **rust** kernel backend (`agent_core_backend: rust`),
streamable_http + stdio MCP both go through the Rust core (`rmcp` via
`openjiuwenrust._rust.PyMcpClient` → `build_client`) — one persistent session
per server, with auto-reconnect on dead SSE sessions. See
`src.jiuwen_nav.tools.rust_mcp_tool`.

When on the **python** kernel backend, MCP uses the official `mcp` Python SDK
(ephemeral per-invoke connections): `ephemeral_stdio_mcp_tool` /
`ephemeral_http_mcp_tool`.

The dispatch is on `AGENT_CORE_BACKEND` (resolved once in `jiuwen_nav._core`),
so switching `agent_core_backend` in config.yaml needs NO code changes here —
the same `create_mcp_tools(...)` entry point is called by `agent.py` either way.

(Note: an earlier revision of this file was python-only and asserted "NO rust
dispatch" — that was written before nav supported the rust backend. nav now
mirrors jiuwen_sa's backend-switched shape.)

A failing server is skipped with a warning - never fatal to the agent.
"""

from __future__ import annotations

import asyncio
import logging
from typing import Any

from src.jiuwen_nav._core import AGENT_CORE_BACKEND, Tool, ToolCard

logger = logging.getLogger(__name__)


async def create_mcp_tools(mcp_servers: dict[str, dict[str, Any]]) -> list[Tool]:
    """For each configured MCP server, list its tool defs and build one
    ``Tool`` per exposed MCP tool. Dispatches on the kernel backend:

    - ``rust`` → :func:`_create_rust_mcp_tools` (Rust core `rmcp`; streamable_http
      + stdio share one ``PyMcpClient`` per server, persistent session).
    - ``python`` → :func:`_create_python_sdk_mcp_tools` (official `mcp` SDK;
      ephemeral per-invoke; stdio via `stdio_client`, http via
      `streamablehttp_client`).

    A failing server is skipped with a warning — never fatal to the agent.
    """
    if not mcp_servers:
        return []

    if AGENT_CORE_BACKEND == "rust":
        return await _create_rust_mcp_tools(mcp_servers)
    return await _create_python_sdk_mcp_tools(mcp_servers)


async def _create_rust_mcp_tools(mcp_servers: dict[str, dict[str, Any]]) -> list[Tool]:
    """Rust-backend path: route every MCP server (streamable_http + stdio)
    through `src.jiuwen_nav.tools.rust_mcp_tool.create_rust_mcp_tools`, which
    builds a `PyMcpClient` (Rust `build_client`) per server. The Rust
    `build_client` factory dispatches on `client_type` internally, so unlike
    the python path there's no stdio/http branch here — both transports are
    one code path on the rust side.

    Servers are connected **concurrently** (asyncio.gather): each server's
    sync connect/list_tools runs in a worker thread (asyncio.to_thread inside
    create_rust_mcp_tools), so the asyncio loop stays responsive AND multiple
    servers come up in parallel. A per-server try/except skips failures with
    a warning — never fatal to the agent.

    The connected clients are cached process-wide (rust_mcp_tool._CLIENT_POOL),
    so the 2nd+ agent request reuses them — no re-connect, near-instant.
    """
    # Lazy import: only loaded under the rust backend (the `openjiuwenrust._rust`
    # PyO3 extension is built/installed under that backend).
    from src.jiuwen_nav.tools.rust_mcp_tool import create_rust_mcp_tools

    async def _one(server_name: str, server_cfg: dict[str, Any]) -> list[Tool]:
        try:
            return await create_rust_mcp_tools(server_name, server_cfg)
        except Exception as e:
            logger.warning(
                "MCP server '%s' (rust backend) failed, skipping: %s",
                server_name, e,
            )
            return []

    # gather returns results in input order; failures → [] (logged above).
    results = await asyncio.gather(
        *(_one(name, cfg) for name, cfg in mcp_servers.items())
    )
    tools: list[Tool] = []
    for server_tools in results:
        tools.extend(server_tools)
    return tools


async def _create_python_sdk_mcp_tools(
    mcp_servers: dict[str, dict[str, Any]],
) -> list[Tool]:
    """Python-backend path: official `mcp` SDK, ephemeral per-invoke.
    Transport is dispatched on the server config:

    - ``transport: streamable_http`` (or a ``url`` with no ``command``) →
      :func:`create_streamable_http_mcp_tools` (``mcp`` SDK
      ``streamablehttp_client``; one connection per invoke).
    - otherwise → :class:`EphemeralStdioMcpTool` (one-shot subprocess per
      invoke, via the ``mcp`` SDK ``stdio_client``).
    """
    # Lazy import: the ephemeral_* modules import the python `mcp` SDK (at
    # function scope inside them). Keeping these here (not at module top)
    # means `pip uninstall mcp` doesn't break the rust backend's module load
    # — this python path is only reached under the python backend.
    from src.jiuwen_nav.tools.ephemeral_stdio_mcp_tool import (
        EphemeralStdioMcpTool,
        list_stdio_mcp_tool_defs,
        stdio_params_from_mcp_config,
    )
    from src.jiuwen_nav.tools.ephemeral_http_mcp_tool import (
        create_streamable_http_mcp_tools,
    )

    tools: list[Tool] = []
    for server_name, server_cfg in mcp_servers.items():
        transport = server_cfg.get("transport")
        url = server_cfg.get("url")
        is_http = bool(transport or url)
        if is_http:
            # Streamable-http (remote) MCP server.
            if not url:
                logger.warning(
                    "MCP server '%s': transport='%s' but missing url, skipping",
                    server_name, transport,
                )
                continue
            try:
                http_tools = await create_streamable_http_mcp_tools(url, server_name)
            except Exception as e:
                logger.warning(
                    "MCP server '%s' (streamable_http) failed to list tools, skipping: %s",
                    server_name, e,
                )
                continue
            tools.extend(http_tools)
            continue

        # stdio MCP server — original path.
        try:
            params = stdio_params_from_mcp_config(server_cfg)
        except Exception as e:
            logger.warning("MCP server '%s' config invalid, skipping: %s", server_name, e)
            continue

        def _get_params(_p=params) -> dict[str, Any]:
            return _p

        try:
            defs = await list_stdio_mcp_tool_defs(params)
        except Exception as e:
            logger.warning("MCP server '%s' failed to list tools, skipping: %s", server_name, e)
            continue

        for d in defs:
            original_name = d.get("name") or ""
            if not original_name:
                continue
            # card.name = original MCP name (call_tool resolves on server);
            # card.id = server-prefixed (resource_mgr lookup uniqueness).
            card = ToolCard(
                id=f"{server_name}_{original_name}",
                name=original_name,
                description=d.get("description") or "",
                input_params=d.get("input_params") or {},
            )
            tools.append(EphemeralStdioMcpTool(card, _get_params))
        logger.info(
            "MCP server '%s': registered %d tools", server_name, len(defs)
        )
    return tools
