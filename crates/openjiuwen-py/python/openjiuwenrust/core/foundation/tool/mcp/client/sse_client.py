"""openjiuwenrust.core.foundation.tool.mcp.client.sse_client — forward.

nav/pc agents lazily import ``McpServerConfig`` from here (for ``mcp_sse``
tool mode — high-amap SSE URL config, NOT the Rust ``PyMcpClient``). The
class is a pure-Python pydantic model actually defined in
``openjiuwen.core.foundation.tool.mcp.base`` and re-exported by the python
``sse_client``; forwarding keeps the deep import path resolving under the rust
backend. The whole module is forwarded (the SSE client itself is pure-python
httpx-based and identical under both backends).
"""
from openjiuwen.core.foundation.tool.mcp.client.sse_client import *  # noqa: F401,F403
from openjiuwen.core.foundation.tool.mcp.client.sse_client import McpServerConfig  # noqa: F401

__all__ = ["McpServerConfig"]
