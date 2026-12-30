"""工具侧数据类型（对齐 openjiuwen.core.foundation.tool.schema）。"""

from __future__ import annotations

import dataclasses
from typing import Any

from .._types import jsonable

__all__ = ["ToolInfo", "ToolOutput"]


class ToolInfo(dict):
    """提供模型工具描述的属性读取，并兼容既有字典调用。"""

    def __init__(self, *, name="", description="", parameters=None, type="function"):
        super().__init__(type=type, name=name, description=description,
                         parameters={} if parameters is None else parameters)

    @property
    def name(self) -> str:
        return self["name"]

    @property
    def description(self) -> str:
        return self["description"]

    @property
    def parameters(self) -> Any:
        return self["parameters"]

    @property
    def type(self) -> str:
        return self["type"]

    def model_dump(self) -> dict:
        return dict(self)

    to_wire = model_dump


@dataclasses.dataclass
class ToolOutput:
    """工具执行结果。

    core 没有对应结构，跨 FFI 时以 dict 形态（`to_wire()`）传递；`success` 必须是
    真实 bool（调用方用 `output.success is False` 判定）。
    """

    success: bool
    data: Any = None
    error: str | None = None
    extracted_content: str | None = None
    include_extracted_content_only_once: bool = False
    long_term_memory: str | None = None

    def __post_init__(self) -> None:
        self.success = bool(self.success)

    def to_wire(self) -> dict:
        return {
            "success": self.success,
            "data": jsonable(self.data),
            "error": self.error,
            "extracted_content": self.extracted_content,
            "include_extracted_content_only_once": self.include_extracted_content_only_once,
            "long_term_memory": self.long_term_memory,
        }

    @classmethod
    def from_wire(cls, data: Any) -> ToolOutput:
        """从 dict / 已有 `ToolOutput` 还原；普通 dict（无 `success` 键）视为成功。"""
        if isinstance(data, ToolOutput):
            return data
        source = dict(data or {})
        known = {field.name for field in dataclasses.fields(cls)}
        if "success" not in source:
            # 普通 dict（工具原始返回值）整体落到 data，视为成功。
            return cls(success=True, data=source)
        return cls(**{key: value for key, value in source.items() if key in known})

    def model_dump(self) -> dict:
        return {field.name: getattr(self, field.name) for field in dataclasses.fields(self)}

    to_dict = model_dump
