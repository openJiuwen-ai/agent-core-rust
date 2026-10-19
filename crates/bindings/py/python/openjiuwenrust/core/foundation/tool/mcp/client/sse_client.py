"""openjiuwenrust.core.foundation.tool.mcp.client.sse_client — McpServerConfig.

Self-contained ``McpServerConfig`` pydantic model. This module previously
forwarded ``from openjiuwen.core.foundation.tool.mcp.client.sse_client import *``
plus ``McpServerConfig``; that forward kept the rust backend dependent on the
``openjiuwen`` package being installed (the star-import pulled in the full
``SseClient`` class, which transitively imports ``McpToolCard`` /
``ToolAuthConfig`` / ``Runner.callback_framework`` — a deep openjiuwen
dependency graph).

Under the rust backend, only ``McpServerConfig`` is ever consumed from this
module (``jiuwen_nav/_core.py`` / ``jiuwen_pc/_core.py`` do
``_mcp_sse_mod.McpServerConfig``; nothing imports the ``SseClient`` class via
this path — the demo's actual SSE transport uses the ``mcp`` package's
``mcp.client.sse.sse_client`` directly in ``amap_mcp_tool.py``, and the rust
MCP path uses ``PyMcpClient``). So the ``SseClient`` re-export was dead weight
that bound the rust backend to ``openjiuwen`` for no runtime benefit. The model
is re-implemented here verbatim from
``openjiuwen.core.foundation.tool.mcp.base.McpServerConfig`` — field names,
types, and defaults match so the rust ``PyMcpClient`` (which takes
``config_json = model_dump_json()``) sees the same wire shape on both backends.
"""
import uuid
from typing import Any, Dict

from pydantic import BaseModel, Field

__all__ = ["McpServerConfig"]


class McpServerConfig(BaseModel):
    """Configuration for an MCP server connection (SSE / streamable-http / etc.).

    ``server_id`` defaults to a fresh uuid4 hex (mirrors openjiuwen source);
    the other fields are set by the caller when building a config for
    ``PyMcpClient`` (rust) or the python ``SseClient`` (openjiuwen backend).
    """

    server_id: str = Field(default_factory=lambda: uuid.uuid4().hex)
    server_name: str
    server_path: str
    client_type: str = "sse"
    params: Dict[str, Any] = Field(default_factory=dict)
    auth_headers: dict = Field(default_factory=dict)
    auth_query_params: Dict[str, str] = Field(default_factory=dict)
