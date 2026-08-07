# Copyright (c) Huawei Technologies Co., Ltd. 2025. All rights reserved.
"""Standard official MCP tools for jiuwen_pc - python openjiuwen, python-only.

Local copy, deliberately decoupled from jiuwen_sa's backend-switched
``mcp_tools`` (which dispatches on ``AGENT_CORE_BACKEND`` and pulls
``Tool``/``ToolCard`` from the rust-switched ``jiuwen_sa._core``). jiuwen_pc
always runs on the python openjiuwen kernel, so MCP here ALWAYS uses the
official ``mcp`` Python SDK (ephemeral per-invoke connections):
``ephemeral_stdio_mcp_tool`` / ``ephemeral_http_mcp_tool``. There is NO rust
dispatch and NO ``openjiuwenrust`` import here - the sa ``agent_core_backend:
rust`` switch can never leak into pc.

A failing server is skipped with a warning - never fatal to the agent.
"""

from __future__ import annotations

import logging
from typing import Any
from src.jiuwen_pc._core import Tool, ToolCard

logger = logging.getLogger(__name__)

async def create_mcp_tools(mcp_servers: dict[str, dict[str, Any]]) -> list[Tool]:
    """For each configured MCP server, list its tool defs and build one
    ``Tool`` per exposed MCP tool, via the official ``mcp`` Python SDK
    (ephemeral per-invoke).

    Transport is dispatched on the server config:

    - ``transport: streamable_http`` (or a ``url`` with no ``command``) ->
      :func:`create_streamable_http_mcp_tools` (``mcp`` SDK
      ``streamablehttp_client``; one connection per invoke).
    - otherwise -> :class:`EphemeralStdioMcpTool` (one-shot subprocess per
      invoke, via the ``mcp`` SDK ``stdio_client``).

    A failing server is skipped with a warning - never fatal to the agent.
    """
    # Lazy import: the ephemeral_* modules import the python `mcp` SDK (at
    # function scope inside them). Keeping these imports here (not at module
    # top) means `pip uninstall mcp` doesn't break the rust backend's module
    # load — this module is imported unconditionally, but only its body needs
    # mcp, and only under the python backend.
    from src.jiuwen_pc.tools.ephemeral_stdio_mcp_tool import (
        EphemeralStdioMcpTool,
        list_stdio_mcp_tool_defs,
        stdio_params_from_mcp_config,
    )
    from src.jiuwen_pc.tools.ephemeral_http_mcp_tool import (
        create_streamable_http_mcp_tools,
    )

    if not mcp_servers:
        return []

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

        # stdio MCP server.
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
