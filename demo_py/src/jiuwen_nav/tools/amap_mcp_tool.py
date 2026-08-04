"""
Amap SSE MCP Tool — connects to 高德官方 MCP Server via SSE transport.

Uses mcp-sdk's sse_client + ClientSession for each invoke call:
- Connect to https://mcp.amap.com/sse?key=xxx
- call_tool(tool_name, arguments)
- Return text result

Factory function create_amap_mcp_tools() connects once to list available tools,
then creates AmapSSEMcPTool instances for each.
"""

import logging
from contextlib import AsyncExitStack
from collections.abc import AsyncIterator
from typing import Any, Optional

from mcp import ClientSession
from mcp.client.sse import sse_client

from openjiuwen.core.foundation.tool.base import Tool, ToolCard

logger = logging.getLogger(__name__)

DEFAULT_MCP_SSE_URL = "https://mcp.amap.com/sse"


class AmapSSEMcPTool(Tool):
    """高德 MCP SSE 工具 — 每次 invoke 连接 SSE server 调用 call_tool。

    Ephemeral connection pattern: connect → call_tool → close.
    Suitable for SSE-based MCP servers like amap-maps-mcp-server.
    """

    def __init__(self, card: ToolCard, mcp_sse_url: str):
        super().__init__(card)
        self._mcp_sse_url = mcp_sse_url

    async def invoke(self, inputs: Any, **kwargs) -> str:
        """Connect to MCP SSE server, call tool, return text result."""
        arguments = inputs if isinstance(inputs, dict) else {}
        stack = AsyncExitStack()
        try:
            client_cm = sse_client(self._mcp_sse_url, sse_read_timeout=300)
            read_write = await stack.enter_async_context(client_cm)
            read, write = read_write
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

            logger.info(f"AmapSSEMcPTool {self._card.name} completed: {len(result_text)} chars")
            return result_text

        except Exception as e:
            logger.error(f"AmapSSEMcPTool {self._card.name} failed: {e}")
            return f"Error calling MCP tool {self._card.name}: {str(e)}"
        finally:
            await stack.aclose()

    async def stream(self, inputs: Any, **kwargs) -> AsyncIterator[str]:
        """Invoke and yield the full result (SSE MCP doesn't support intermediate chunks)."""
        result = await self.invoke(inputs, **kwargs)
        yield result


async def create_amap_mcp_tools(amap_api_key: str = "", mcp_sse_url: str = "") -> list:
    """Connect to 高德 MCP SSE server, list tools, and create AmapSSEMcPTool instances.

    Args:
        amap_api_key: 高德 API key (used to build SSE URL if mcp_sse_url not provided)
        mcp_sse_url: Full SSE URL (default: https://mcp.amap.com/sse?key={amap_api_key})

    Returns:
        List of AmapSSEMcPTool instances
    """
    if not mcp_sse_url:
        if not amap_api_key:
            raise ValueError("需要提供 amap_api_key 或 mcp_sse_url")
        mcp_sse_url = f"{DEFAULT_MCP_SSE_URL}?key={amap_api_key}"

    logger.info(f"Connecting to amap MCP SSE server: {mcp_sse_url.split('?')[0]}...")

    stack = AsyncExitStack()
    try:
        client_cm = sse_client(mcp_sse_url, sse_read_timeout=300)
        read_write = await stack.enter_async_context(client_cm)
        read, write = read_write
        session = await stack.enter_async_context(
            ClientSession(read, write)
        )
        await session.initialize()

        tools_response = await session.list_tools()

        tools = []
        for t in tools_response.tools:
            tool_card = ToolCard(
                id=t.name,
                name=t.name,
                description=getattr(t, "description", "") or "",
                input_params=getattr(t, "inputSchema", {}) or {},
            )
            tool = AmapSSEMcPTool(card=tool_card, mcp_sse_url=mcp_sse_url)
            tools.append(tool)
            logger.info(f"Registered amap MCP tool: {t.name}")

        logger.info(f"Loaded {len(tools)} tools from amap MCP SSE server")
        return tools

    except Exception as e:
        logger.error(f"Failed to connect to amap MCP SSE server: {e}")
        raise
    finally:
        await stack.aclose()
