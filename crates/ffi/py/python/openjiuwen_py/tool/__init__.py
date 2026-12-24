"""`openjiuwen.core.foundation.tool` bindings（权威工具路径）。

`Tool` / `ToolCard` / `LocalFunction` 是纯 Python 实现（见 `base.py`），注册到
core 时由 Rust `PyToolBridge` 适配；旧版 Rust 类仍可在 `openjiuwen_py.runner`
的 `LegacyTool` / `LegacyToolCard` / `LegacyLocalFunction` 下使用。
"""

from .base import LocalFunction, Tool, ToolCard, ToolExposure, ValidationError
from .types import ToolInfo, ToolOutput
from .._rust import default_client_output, is_client_tool

__all__ = [
    "LocalFunction",
    "Tool",
    "ToolCard",
    "ToolExposure",
    "ToolInfo",
    "ToolOutput",
    "ValidationError",
    "default_client_output",
    "is_client_tool",
    "tool",
]


def tool(func=None, **metadata):
    """Mark a function as a tool (Python-side decorator parity)."""

    def decorate(fn):
        fn.__tool__ = {"name": metadata.get("name", fn.__name__), **metadata}
        return fn

    return decorate(func) if callable(func) else decorate
