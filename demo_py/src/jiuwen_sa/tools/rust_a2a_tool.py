"""Rust-backed A2A call tools for jiuwen_sa on the rust core backend.

Mirrors `A2ASSECallTool` / `A2APollingCallTool` in `a2a_tool.py`, but routes
the A2A wire protocol through the Rust `LfA2aClient` (a2a_client_lf, JSON-RPC
over HTTP + SSE) exposed via PyO3 as `openjiuwenrust._rust.A2aClient`.

Wire parity: the Rust client speaks A2A v1 spec method names
(`message/send` / `message/stream`); the nav/pc servers accept these via
`enable_v0_3_compat=True`. So switching jiuwen_sa to the rust core needs zero
business-code change — `a2a_tool.create_a2a_nav_tool` / `create_a2a_pc_tool`
dispatch to `create_rust_a2a_nav_tool` / `create_rust_a2a_pc_tool` here when
`AGENT_CORE_BACKEND == "rust"`.

Return contract: `invoke` returns `{"result": <text>}` (the merged final text
with `*_chunk` artifacts filtered out by Rust), matching the `{"result": text}`
convention used by `rust_mcp_tool.RustMcpTool`. `stream` yields each artifact's
`part.text` (including chunks) for token-by-token streaming to the frontend.
"""

from __future__ import annotations

import asyncio
import json
import logging
from typing import Any, AsyncIterator, Dict, Optional, Tuple

from openjiuwenrust.core.foundation.tool import Tool, ToolCard
from openjiuwenrust._rust import A2aClient as PyA2aClient

logger = logging.getLogger(__name__)

DEFAULT_TIMEOUT = 180.0  # mirrors A2ASSECallTool.DEFAULT_TIMEOUT

# Process-wide pool: one PyA2aClient per endpoint, shared across sessions.
# Mirrors rust_mcp_tool._CLIENT_POOL. A2A clients are stateless past the
# reqwest connection pool, so reuse is safe and avoids re-handshaking.
_CLIENT_POOL: Dict[str, PyA2aClient] = {}
_POOL_LOCK = asyncio.Lock()


def _config_json(endpoint: str) -> str:
    return json.dumps({"endpoint": endpoint, "streaming": True})


def _request_json(inputs: Any) -> str:
    """Build the A2A request JSON from tool inputs (`{query, conversation_id}`)."""
    if isinstance(inputs, str):
        inputs = {"query": inputs}
    if not isinstance(inputs, dict):
        inputs = {"query": str(inputs)}
    payload = {
        "query": inputs.get("query", ""),
        "conversation_id": inputs.get("conversation_id", "a2a_call"),
    }
    return json.dumps(payload)


async def _get_pooled_client(endpoint: str) -> PyA2aClient:
    """Get or create a pooled PyA2aClient for the endpoint."""
    async with _POOL_LOCK:
        client = _CLIENT_POOL.get(endpoint)
        if client is None:
            client = PyA2aClient(_config_json(endpoint))
            _CLIENT_POOL[endpoint] = client
            logger.info("rust A2A client created for endpoint=%s", endpoint)
    return client


class RustA2aCallTool(Tool):
    """A2A tool backed by the Rust `LfA2aClient` (PyO3 `A2aClient`).

    `invoke` runs the SSE stream to completion and returns the terminal text
    (`*_chunk` artifacts filtered out by Rust). `stream` yields each artifact's
    `part.text` live (token-by-token), matching `A2ASSECallTool.stream`.
    """

    def __init__(self, card: ToolCard, endpoint: str, timeout: float = DEFAULT_TIMEOUT):
        super().__init__(card)
        self._endpoint = endpoint
        self._timeout = timeout

    async def invoke(self, inputs: Any, **kwargs) -> Dict[str, str]:
        """Call remote agent via Rust A2A client, return `{"result": text}`."""
        request_json = _request_json(inputs)
        if not json.loads(request_json).get("query"):
            return {"result": "Error: empty query provided to remote agent"}

        try:
            client = await _get_pooled_client(self._endpoint)
            # PyA2aClient.send_message is SYNC (block_on inside Rust). Run it
            # in a worker thread so it doesn't block the asyncio event loop —
            # same pattern as rust_mcp_tool's asyncio.to_thread for connect/list.
            text = await asyncio.to_thread(
                client.send_message, request_json, self._timeout
            )
            if text:
                logger.info(
                    "rust A2A invoke %s -> %d chars", self.card.name, len(text)
                )
                return {"result": text}
            logger.warning("rust A2A invoke %s returned empty", self.card.name)
            return {"result": "Remote agent completed but returned no text content"}
        except Exception as e:
            logger.error("rust A2A invoke %s error: %s", self.card.name, e, exc_info=True)
            return {"result": f"Error calling remote agent: {e}"}

    async def stream(self, inputs: Any, **kwargs) -> AsyncIterator[str]:
        """Stream each artifact's text (including chunks) from the remote agent."""
        request_json = _request_json(inputs)
        if not json.loads(request_json).get("query"):
            yield "Error: empty query provided to remote agent"
            return

        try:
            client = await _get_pooled_client(self._endpoint)
            # send_streaming returns a PyO3 async iterator of A2aEvent dicts.
            # It internally block_on's the initial send_streaming_message call
            # (GIL-released), then drives the SSE stream on a tokio task — so
            # __anext__ is non-blocking. We still need the asyncio loop free,
            # which it is (the iterator's awaitables run on the loop).
            iterator = client.send_streaming(request_json, self._timeout)
            try:
                while True:
                    # PyO3 async iterator: call __anext__ via the async protocol.
                    # The iterator yields dict events {kind, ...} or raises
                    # StopAsyncIteration.
                    ev = await iterator.__anext__()
                    for text in _extract_artifact_texts(ev):
                        yield text
            except StopAsyncIteration:
                pass
            except Exception as e:
                logger.warning("rust A2A stream %s error: %s", self.card.name, e)
                yield f"Error streaming from {self.card.name}: {e}"
        except Exception as e:
            logger.error("rust A2A stream %s setup error: %s", self.card.name, e)
            yield f"Error streaming from {self.card.name}: {e}"


def _extract_artifact_texts(event: Any) -> list:
    """Pull `part.text` strings from an A2aEvent dict (ArtifactUpdate kind)."""
    if not isinstance(event, dict):
        return []
    kind = event.get("kind")
    if kind == "ArtifactUpdate":
        artifact = event.get("event", {}).get("artifact", {})
        texts = []
        for part in artifact.get("parts", []):
            t = part.get("text")
            if t:
                texts.append(t)
        return texts
    if kind == "Message":
        texts = []
        for part in event.get("message", {}).get("parts", []):
            t = part.get("text")
            if t:
                texts.append(t)
        return texts
    return []


def _make_tool_card(
    tool_id: str, description: str, query_description: str
) -> ToolCard:
    return ToolCard(
        id=tool_id,
        name=tool_id,
        description=description,
        input_params={
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": query_description,
                },
            },
            "required": ["query"],
        },
    )


def create_rust_a2a_nav_tool(nav_url: str) -> RustA2aCallTool:
    """Create a Rust-backed A2A call tool for jiuwen_nav."""
    card = _make_tool_card(
        "call_jiuwen_nav",
        "导航路线规划 agent。当用户提到路线规划、驾车导航、从A到B怎么走、出行建议等导航相关问题时，必须调用此工具而不是自己回答。agent 使用高德地图提供驾车路径规划（起点终点→路线距离时长转弯指示）。",
        "导航需求描述，需包含起点和终点。示例：'规划从北京到西安的驾车路线'、'从天安门开车到颐和园怎么走'",
    )
    return RustA2aCallTool(card=card, endpoint=nav_url)


def create_rust_a2a_pc_tool(pc_url: str) -> RustA2aCallTool:
    """Create a Rust-backed A2A call tool for jiuwen_pc."""
    card = _make_tool_card(
        "call_jiuwen_pc",
        "PC 控制 agent。用于系统命令、文件管理、进程监控、桌面自动化（鼠标键盘操控、截图、OCR 识别）。遇到系统操控、桌面自动化等问题时，必须调用此工具而不是自己回答。",
        "PC 控制需求描述，需明确具体的操作目标。示例：'截图当前屏幕并识别文字'、'打开记事本输入hello'",
    )
    return RustA2aCallTool(card=card, endpoint=pc_url)


async def cleanup_pooled_clients() -> None:
    """Destroy all pooled A2A clients (call on agent shutdown)."""
    async with _POOL_LOCK:
        for endpoint, client in _CLIENT_POOL.items():
            try:
                await asyncio.to_thread(client.destroy)
                logger.info("rust A2A client destroyed: %s", endpoint)
            except Exception as e:
                logger.warning("rust A2A client destroy %s error: %s", endpoint, e)
        _CLIENT_POOL.clear()
