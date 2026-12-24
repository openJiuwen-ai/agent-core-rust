"""类型层公共工具：JSON 规范化与 wire 转换约定。

约定：

- 每个跨 FFI 的类型都提供 `to_wire()`（core serde 形状）与 `from_wire(data)`；
- Rust 侧 `py_to_value` 优先调用 `to_wire()`，其次才是 `model_dump` / `to_dict`；
- `model_dump()` / `to_dict()` 返回 **Python 形状**（含 core 没有的扩展字段），
  供 Python 侧日志、断言与回填使用，不用于跨 FFI。
"""

from __future__ import annotations

import dataclasses
import enum
import uuid
from typing import Any

__all__ = ["jsonable", "new_card_id"]


def new_card_id() -> str:
    """生成 core `BaseCard` 约定的 32 位无横线 hex id。"""
    return uuid.uuid4().hex


def _config_bool(value: Any, name: str) -> bool:
    """按配置字段的布尔语义解析，避免字符串 "false" 被当成真值。"""
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)) and value in (0, 1):
        return bool(value)
    if isinstance(value, bytes):
        value = value.decode("ascii", errors="replace")
    if isinstance(value, str):
        text = value.lower()
        if text in ("false", "0", "no", "off", "n", "f"):
            return False
        if text in ("true", "1", "yes", "on", "y", "t"):
            return True
    raise ValueError(f"{name} must be a boolean")


def jsonable(value: Any) -> Any:
    """把任意 Python 值规范成 JSON 可表示的结构。

    处理 dataclass、`Enum`、带 `to_wire` / `model_dump` / `to_dict` 的对象，以及
    dict / list / tuple / set 容器；其余对象原样返回，由 Rust 侧 `py_to_value`
    决定是否报错。
    """
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    if isinstance(value, enum.Enum):
        return jsonable(value.value)
    if isinstance(value, dict):
        return {str(key): jsonable(item) for key, item in value.items()}
    if isinstance(value, (list, tuple, set, frozenset)):
        return [jsonable(item) for item in value]
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return {field.name: jsonable(getattr(value, field.name)) for field in dataclasses.fields(value)}
    for method in ("to_wire", "model_dump", "to_dict"):
        candidate = getattr(value, method, None)
        if callable(candidate):
            return jsonable(candidate())
    return value
