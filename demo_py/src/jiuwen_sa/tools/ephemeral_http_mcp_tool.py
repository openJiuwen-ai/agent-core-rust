# Copyright (c) Huawei Technologies Co., Ltd. 2025. All rights reserved.
"""Streamable-HTTP MCP tool — one connection per invoke.

Uses the official `mcp`
Python SDK's `streamablehttp_client` (Streamable HTTP transport, single
endpoint: POST JSON-RPC + GET SSE stream). Used for modelscope-hosted MCP
servers (fetch / 12306 / stock / flight), all of which expose
`type: streamable_http`.

`streamablehttp_client` yields a 3-tuple `(read, write, get_session_id)` —
unlike `sse_client`'s 2-tuple. The `get_session_id` callback is unused here
(we don't need to resume sessions); only read/write feed ClientSession.

Factory `create_streamable_http_mcp_tools(url, server_name)` connects once to
list available tools, then creates one `EphemeralHttpMcpTool` per tool.
"""

from __future__ import annotations

import logging
from collections.abc import AsyncIterator
from contextlib import AsyncExitStack
from typing import Any

from src.jiuwen_sa._core import Tool, ToolCard

logger = logging.getLogger(__name__)


class EphemeralHttpMcpTool(Tool):
    """Streamable-HTTP MCP tool — connect → call_tool → close per invoke.

    Ephemeral connection pattern: each invoke opens a fresh streamable-http
    connection, calls the tool, and closes. Suitable for remote MCP servers
    like modelscope-hosted fetch/12306/stock/flight.
    """

    def __init__(self, card: ToolCard, url: str):
        super().__init__(card)
        self._url = url

    async def invoke(self, inputs: Any, **kwargs) -> str:
        """Connect to the MCP streamable-http server, call tool, return text."""
        # Lazy import: the python `mcp` SDK is only needed for this
        # python-backend ephemeral path. Under the rust backend this module is
        # imported (via mcp_tools) but never invoked — keeping the import here
        # means `pip uninstall mcp` doesn't break the rust backend's module load.
        from mcp import ClientSession
        from mcp.client.streamable_http import streamablehttp_client

        arguments = inputs if isinstance(inputs, dict) else {}
        stack = AsyncExitStack()
        try:
            # streamablehttp_client yields (read, write, get_session_id).
            read, write, _get_session_id = await stack.enter_async_context(
                streamablehttp_client(self._url)
            )
            session = await stack.enter_async_context(
                ClientSession(read, write)
            )
            await session.initialize()

            tool_result = await session.call_tool(self._card.name, arguments=arguments)

            result_text = ""
            if tool_result.content:
                for part in tool_result.content:
                    if hasattr(part, "text") and part.text:
                        result_text += part.text

            logger.info(
                "EphemeralHttpMcpTool %s completed: %d chars",
                self._card.name, len(result_text)
            )
            return result_text

        except Exception as e:
            logger.error("EphemeralHttpMcpTool %s failed: %s", self._card.name, e)
            return f"Error calling MCP tool {self._card.name}: {e}"
        finally:
            await stack.aclose()

    async def stream(self, inputs: Any, **kwargs) -> AsyncIterator[str]:
        """Invoke and yield the full result (streamable-http has no mid-call chunks)."""
        result = await self.invoke(inputs, **kwargs)
        yield result


async def list_streamable_http_mcp_tool_defs(url: str) -> list[dict[str, Any]]:
    """One-shot connect to list tool defs, then disconnect.

    Returns list of {name, description, input_params} for building tool cards.
    """
    from mcp import ClientSession
    from mcp.client.streamable_http import streamablehttp_client

    stack = AsyncExitStack()
    try:
        read, write, _get_session_id = await stack.enter_async_context(
            streamablehttp_client(url)
        )
        session = await stack.enter_async_context(
            ClientSession(read, write)
        )
        await session.initialize()
        tools_response = await session.list_tools()
        rows: list[dict[str, Any]] = []
        for t in tools_response.tools:
            rows.append(
                {
                    "name": t.name,
                    "description": getattr(t, "description", "") or "",
                    "input_params": getattr(t, "inputSchema", {}) or {},
                }
            )
        return rows
    finally:
        await stack.aclose()


async def create_streamable_http_mcp_tools(
    url: str, server_name: str
) -> list[Tool]:
    """Connect to a streamable-http MCP server, list tools, build Tool list.

    A failing server raises (caller — `create_mcp_tools` — skips it with a
    warning, never fatal to the agent).

    Args:
        url: Full streamable-http endpoint URL.
        server_name: Server name (used for card id prefix + logging).

    Returns:
        List of EphemeralHttpMcpTool instances.
    """
    logger.info("Connecting to streamable-http MCP server '%s': %s", server_name, url)
    defs = await list_streamable_http_mcp_tool_defs(url)
    tools: list[Tool] = []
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
        tools.append(EphemeralHttpMcpTool(card=card, url=url))
        logger.info("Registered streamable-http MCP tool: %s/%s", server_name, original_name)
    logger.info(
        "Loaded %d tools from streamable-http MCP server '%s'", len(tools), server_name
    )
    return tools
