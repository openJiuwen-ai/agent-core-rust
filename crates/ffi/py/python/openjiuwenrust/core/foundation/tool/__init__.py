"""openjiuwenrust.core.foundation.tool — Tool, ToolCard.

`Tool` is the ABC shell (block 3) that jiuwen_sa subclasses; `ToolCard` is the
metadata class bridged from Rust. Both `foundation.tool` and `foundation.tool.base`
expose the same names (jiuwen_sa imports from both paths).
"""
from .base import Tool, ToolCard

__all__ = ["Tool", "ToolCard"]
