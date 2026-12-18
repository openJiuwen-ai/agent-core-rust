"""工具基类与卡片（对齐 openjiuwen `core.foundation.tool`）。

设计：Python 侧是纯 Python 基类，不使用 `#[pyclass(subclass)]`；
只有跨越 FFI 注册到 core（`ResourceMgr.add_tool` / 能力管理器）时，Rust 才用
`PyToolBridge` 读取 `card` 属性与 `invoke` / `stream` 绑定方法。

`LocalFunction` 的传参约定与 openjiuwen 一致：`func(**inputs)`（按签名解包），
并支持 async handler；旧的 `Tool(card, func)` 单参约定仍由 `_rust.Tool` 保留。
"""

from __future__ import annotations

import abc
import asyncio
import copy
import contextvars
import enum
import inspect
import math
import re
from collections.abc import AsyncIterator, Callable
from typing import Any

from .._types import jsonable, new_card_id
from ..common import BaseError

DEFAULT_TOOL_TIMEOUT_S = 300.0
HARD_CAP_TOOL_TIMEOUT_S = 3600.0

__all__ = ["LocalFunction", "Tool", "ToolCard", "ToolExposure", "ValidationError"]


class ValidationError(BaseError, ValueError):
    """工具参数不符合声明，函数体尚未执行。"""


class ToolExposure(str, enum.Enum):
    """工具暴露方式（Python-only：core `ToolCard` 无此字段）。"""

    DIRECT = "direct"
    DEFERRED = "deferred"

    def __str__(self) -> str:
        return self.value


class ToolCard:
    """工具卡片。

    wire 形状对齐 core `tools::tool_card::ToolCard`（`BaseCard` 扁平字段 +
    `input_params` / `properties` / `timeout_ms` / `parallel_safe`）。
    """

    __slots__ = (
        "id",
        "name",
        "description",
        "exposure",
        "input_params",
        "properties",
        "parallel_safe",
        "stateless",
        "idempotent",
        "timeout_ms",
    )

    def __init__(
        self,
        id: str | None = None,
        name: str = "",
        description: str = "",
        input_params: Any = None,
        properties: dict | None = None,
        *,
        exposure: ToolExposure | str = ToolExposure.DIRECT,
        parallel_safe: bool = True,
        stateless: bool = False,
        idempotent: bool = False,
        timeout_ms: int | None = None,
    ) -> None:
        self.id = id or new_card_id()
        self.name = name
        self.description = description
        self.exposure = exposure if isinstance(exposure, ToolExposure) else ToolExposure(exposure)
        self.input_params = {} if input_params is None else input_params
        self.properties = dict(properties or {})
        self.parallel_safe = bool(parallel_safe)
        self.stateless = bool(stateless)
        self.idempotent = bool(idempotent)
        self.timeout_ms = timeout_ms

    def resolve_timeout_seconds(self) -> float:
        """解析工具等待超时（秒）：优先 `timeout_ms`，其次 `properties.resilience.timeout_s`，默认 300s，禁用普通超时仍保 3600s 硬上限。"""
        if self.timeout_ms is not None:
            ms = int(self.timeout_ms)
            if ms <= 0:
                return HARD_CAP_TOOL_TIMEOUT_S
            return min(ms / 1000.0, HARD_CAP_TOOL_TIMEOUT_S)
        resilience = self.properties.get("resilience") if isinstance(self.properties, dict) else None
        if isinstance(resilience, dict) and "timeout_s" in resilience:
            raw = resilience.get("timeout_s")
            if raw is None:
                return HARD_CAP_TOOL_TIMEOUT_S
            try:
                sec = float(raw)
            except (TypeError, ValueError):
                return DEFAULT_TOOL_TIMEOUT_S
            if sec <= 0:
                return HARD_CAP_TOOL_TIMEOUT_S
            return min(sec, HARD_CAP_TOOL_TIMEOUT_S)
        return DEFAULT_TOOL_TIMEOUT_S

    def to_wire(self) -> dict:
        """core `ToolCard` wire。

        `input_params` 是 core `ToolCard` 的字段名；`parameters` 是 core `ToolInfo`
        的字段名（`ToolCard::tool_info` 输出形状）。两者都写，保证同一个卡片既能
        反序列化成 `Vec<ToolCard>`，也能反序列化成 `Vec<ToolInfo>` 而不丢 schema。
        """
        params = jsonable(self.input_params)
        wire: dict[str, Any] = {
            "id": self.id,
            "name": self.name,
            "description": self.description,
            "input_params": params,
            "parameters": params,
            "properties": jsonable(self.properties),
            "parallel_safe": bool(self.parallel_safe),
        }
        if self.timeout_ms is not None:
            wire["timeout_ms"] = int(self.timeout_ms)
        else:
            resilience = (
                self.properties.get("resilience") if isinstance(self.properties, dict) else None
            )
            if isinstance(resilience, dict) and "timeout_s" in resilience:
                wire["timeout_ms"] = int(round(self.resolve_timeout_seconds() * 1000))
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> ToolCard:
        if isinstance(data, ToolCard):
            return data
        source = dict(data or {})
        input_params = source.get("input_params")
        if input_params is None:
            input_params = source.get("parameters")
        return cls(
            id=source.get("id") or None,
            name=source.get("name") or "",
            description=source.get("description") or "",
            input_params=input_params,
            properties=source.get("properties"),
            exposure=source.get("exposure", ToolExposure.DIRECT),
            parallel_safe=source.get("parallel_safe", True),
            stateless=source.get("stateless", False),
            idempotent=source.get("idempotent", False),
            timeout_ms=source.get("timeout_ms"),
        )

    def model_dump(self) -> dict:
        return {
            "id": self.id,
            "name": self.name,
            "description": self.description,
            "exposure": self.exposure.value,
            "input_params": self.input_params,
            "properties": dict(self.properties),
            "parallel_safe": self.parallel_safe,
            "stateless": self.stateless,
            "idempotent": self.idempotent,
            "timeout_ms": self.timeout_ms,
        }

    to_dict = model_dump

    def tool_info(self) -> dict:
        """OpenAI `tools` 条目形状（与 core `ToolCard::tool_info` 一致）。"""
        name = self.name.strip() or self.id
        return {
            "type": "function",
            "name": name,
            "description": self.description,
            "parameters": jsonable(self.input_params),
        }

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ToolCard):
            return NotImplemented
        return self.model_dump() == other.model_dump()

    def __repr__(self) -> str:
        return f"ToolCard(id={self.id!r}, name={self.name!r})"


class Tool(abc.ABC):
    """工具抽象基类。

    子类实现 `async def invoke(self, inputs, **kwargs)` 与 async generator
    `stream(self, inputs, **kwargs)`；`card` 是只读属性。
    """

    def __init__(self, card: ToolCard) -> None:
        self._card = card if isinstance(card, ToolCard) else ToolCard.from_wire(card)

    @property
    def card(self) -> ToolCard:
        return self._card

    def is_parallel_safe(self) -> bool:
        return bool(self._card.parallel_safe)

    @abc.abstractmethod
    async def invoke(self, inputs: dict, **kwargs: Any) -> Any:
        """执行工具并返回结果（通常是 `ToolOutput`）。"""

    @abc.abstractmethod
    def stream(self, inputs: dict, **kwargs: Any) -> AsyncIterator[Any]:
        """流式执行；实现必须是 async generator。"""


class LocalFunction(Tool):
    """把普通可调用对象包装成工具。

    `invoke` 按 openjiuwen 约定用 `func(**inputs)` 调用（按签名解包），并支持
    async handler；`render` 参数保留但当前不参与执行（core 无对应能力）。

    独立调用与 Agent 派发均在进入函数体前检查参数。默认空 schema 仅接受无参调用，
    接受任意关键字的工具须声明 `additionalProperties=True`。
    """

    def __init__(self, card: ToolCard, func: Callable[..., Any], render: Callable[..., Any] | None = None) -> None:
        super().__init__(card)
        self._func = func
        self._render = render

    @property
    def func(self) -> Callable[..., Any]:
        return self._func

    @property
    def render(self) -> Callable[..., Any] | None:
        return self._render

    async def invoke(self, inputs: dict | None = None, **kwargs: Any) -> Any:
        skip_none = bool(kwargs.get("skip_none_value", False))
        run_sync_in_thread = _managed_call.get() or bool(kwargs.get("_run_sync_in_thread", False))
        if inputs is not None and not isinstance(inputs, dict):
            err = TypeError(f"Tool '{self._card.name}' expects dict inputs, got {type(inputs).__name__}")
            err._ojw_dispatched = False  # type: ignore[attr-defined]
            err._ojw_tool_stage = "validation"  # type: ignore[attr-defined]
            raise err
        try:
            supplied = {k: v for k, v in (inputs or {}).items() if not (skip_none and v is None)}
            payload = _format_value(self._card.input_params, supplied, "$")
        except (ValueError, TypeError, re.error, AttributeError) as exc:
            exc._ojw_dispatched = False
            exc._ojw_tool_stage = "validation"
            raise
        # 派发前严格签名绑定：缺参/多余参数报错恒标 dispatched=False，绝不进入业务函数体。
        try:
            sig = inspect.signature(self._func)
        except (TypeError, ValueError):
            sig = None
        if sig is not None:
            try:
                sig.bind(**payload)
            except TypeError as exc:
                exc._ojw_dispatched = False  # type: ignore[attr-defined]
                exc._ojw_tool_stage = "validation"  # type: ignore[attr-defined]
                raise

        try:
            if run_sync_in_thread and not inspect.iscoroutinefunction(self._func):
                result = await asyncio.to_thread(self._func, **payload)
            else:
                result = self._func(**payload)
            if inspect.isawaitable(result):
                result = await result
            return result
        except BaseException as exc:
            if not isinstance(exc, asyncio.CancelledError):
                if not hasattr(exc, "_ojw_dispatched"):
                    try:
                        exc._ojw_dispatched = True  # type: ignore[attr-defined]
                    except (AttributeError, TypeError):
                        pass
                if not hasattr(exc, "_ojw_tool_stage"):
                    try:
                        exc._ojw_tool_stage = "execution"  # type: ignore[attr-defined]
                    except (AttributeError, TypeError):
                        pass
            raise

    async def stream(self, inputs: dict | None = None, **kwargs: Any) -> AsyncIterator[Any]:
        yield await self.invoke(inputs, **kwargs)


_TRUE_TEXT = frozenset({"true", "1", "yes", "y", "on"})
_FALSE_TEXT = frozenset({"false", "0", "no", "n", "off"})


def _declared_types(spec: dict) -> tuple[str, ...]:
    declared = spec.get("type")
    if isinstance(declared, str):
        return (declared,)
    if isinstance(declared, (list, tuple)):
        return tuple(str(item) for item in declared)
    return ()


def _invalid(path: str, reason: str) -> ValidationError:
    return ValidationError("SCHEMA_VALIDATE_INVALID", msg=f"validate data with schema failed, {path}: {reason}")


def _coerce_scalar(value: Any, target: str) -> Any:
    """仅对数值和布尔类型做转换，避免将非法参数静默转成字符串。"""
    if target in ("integer", "number"):
        if isinstance(value, str):
            text = value.strip()
            try:
                if re.fullmatch(r"[+-]?[0-9]+", text):
                    return int(text)
                if target == "number":
                    return float(text)
            except ValueError:
                pass
        if target == "integer" and isinstance(value, float) and value.is_integer():
            return int(value)
    if target == "boolean":
        if isinstance(value, str):
            text = value.strip().lower()
            if text in _TRUE_TEXT | _FALSE_TEXT:
                return text in _TRUE_TEXT
        if type(value) is int and value in (0, 1):
            return bool(value)
    return value


_JSON_TYPES = {
    dict: "object",
    list: "array",
    tuple: "array",
    str: "string",
    int: "integer",
    float: "number",
    bool: "boolean",
    type(None): "null",
}


def _matches(value: Any, kinds: tuple[str, ...]) -> bool:
    actual = _JSON_TYPES.get(type(value))
    return actual in kinds or (actual == "integer" and "number" in kinds)


def _json_equal(value: Any, other: Any) -> bool:
    # Python 的 True == 1，对象和数组内的布尔常量也要与数值分开比较。
    if isinstance(value, dict) and isinstance(other, dict):
        return value.keys() == other.keys() and all(_json_equal(item, other[key]) for key, item in value.items())
    if isinstance(value, (list, tuple)) and isinstance(other, (list, tuple)):
        return len(value) == len(other) and all(_json_equal(a, b) for a, b in zip(value, other))
    return isinstance(value, bool) == isinstance(other, bool) and value == other


def _format_object(schema: dict, value: dict, path: str) -> dict:
    properties = schema.get("properties", {})
    required = schema.get("required", [])
    for name in required:
        if name not in value:
            raise _invalid(f"{path}.{name}", "missing required argument")
    # 函数的关键字参数默认封闭。未声明字段的嵌套 object 可用作自由键值映射。
    extra = schema.get("additionalProperties", path != "$" and "properties" not in schema)
    result = {}
    for name, item in value.items():
        spec = properties.get(name, extra)
        if spec is False:
            if "additionalProperties" in schema:
                raise _invalid(f"{path}.{name}", "unexpected argument")
            raise ValidationError(
                "SCHEMA_FORMAT_INVALID", msg=f"format data with schema failed, {path}.{name}: extra_forbidden"
            )
        result[name] = _format_value(spec, item, f"{path}.{name}")
    for name, spec in properties.items():
        if name not in result and isinstance(spec, dict) and "default" in spec:
            default = copy.deepcopy(spec["default"])
            # 省略可选参数时可使用空默认值。显式 null 仍按声明校验。
            result[name] = _format_value(spec, default, f"{path}.{name}", is_default=True)
    return result


def _format_value(schema: Any, value: Any, path: str, *, is_default: bool = False) -> Any:
    """递归格式化并检查声明的常用约束，直调和托管路径共用这一个入口。"""
    if schema is True:
        return value
    if not isinstance(schema, dict):
        raise _invalid(path, "invalid or forbidden schema")
    kinds = () if is_default and value is None else _declared_types(schema)
    if kinds and not _matches(value, kinds):
        for target in kinds:
            candidate = _coerce_scalar(value, target)
            if _matches(candidate, kinds):
                value = candidate
                break
        else:
            raise _invalid(path, f"expected {' or '.join(kinds)}")
    if isinstance(value, dict):
        value = _format_object(schema, value, path)
    elif isinstance(value, (list, tuple)):
        if not schema.get("minItems", 0) <= len(value) <= schema.get("maxItems", math.inf):
            raise _invalid(path, "invalid item count")
        value = [
            _format_value(schema.get("items", True), item, f"{path}[{i}]")
            for i, item in enumerate(value)
        ]
    # 比较最终交给用户函数的值，包括递归转换的元素和补齐的默认字段。
    if "enum" in schema and not any(_json_equal(value, item) for item in schema["enum"]):
        raise _invalid(path, "value outside enum")
    if "const" in schema and not _json_equal(value, schema["const"]):
        raise _invalid(path, "unexpected value")
    if isinstance(value, str):
        if not schema.get("minLength", 0) <= len(value) <= schema.get("maxLength", math.inf):
            raise _invalid(path, "invalid string length")
        if "pattern" in schema and not re.search(schema["pattern"], value):
            raise _invalid(path, "string does not match pattern")
    if type(value) in (int, float):
        if isinstance(value, float) and not math.isfinite(value):
            raise _invalid(path, "expected a finite number")
        if not schema.get("minimum", -math.inf) <= value <= schema.get("maximum", math.inf):
            raise _invalid(path, "outside numeric range")
        if not schema.get("exclusiveMinimum", -math.inf) < value < schema.get("exclusiveMaximum", math.inf):
            raise _invalid(path, "outside exclusive range")
    return value


# 用调用上下文传递执行策略，避免给用户工具的严格签名注入额外参数。
_managed_call = contextvars.ContextVar("openjiuwen_py.managed_tool", default=False)


def _managed_invoke(invoke):
    try:
        inspect.signature(invoke).bind({}, session=None)
    except (TypeError, ValueError):
        accepts_session = False
    else:
        accepts_session = True

    card = getattr(getattr(invoke, "__self__", None), "card", None)

    async def emit(stage: str, *, cancelled: bool = False):
        if not isinstance(card, ToolCard):
            return
        # 只有实际进入工具的那一层派发一次。全局事件只携带注册元数据，
        # 避免把私有 Session、工具输入或无法序列化的业务结果传入全局注册表。
        from ..runner import Runner

        metadata = {"cancelled": True} if cancelled else {}
        try:
            await Runner.callback_framework.trigger(
                f"_framework:tool_call_{stage}", tool_name=card.name, tool_id=card.id, **metadata
            )
        except Exception as exc:
            # 监控派发失败时保留异常身份。启动事件先于业务调用，完成事件失败不能重放工具。
            if stage != "error":
                exc._ojw_dispatched = stage == "finished"
                exc._ojw_tool_stage = f"runner_{stage}"
            raise

    async def run(payload, session=None):
        kwargs = {"session": session} if accepts_session else {}
        token = _managed_call.set(True)
        try:
            await emit("started")
            if inspect.iscoroutinefunction(invoke):
                result = await invoke(payload, **kwargs)
            else:
                result = await asyncio.to_thread(invoke, payload, **kwargs)
                if inspect.isawaitable(result):
                    result = await result
        except (asyncio.CancelledError, Exception) as exc:
            try:
                await emit("error", cancelled=isinstance(exc, asyncio.CancelledError))
            except (asyncio.CancelledError, Exception):
                # 错误上报失败或被取消，保留工具或启动事件抛出的原异常。
                pass
            raise
        else:
            # finished 本身即终态。派发失败应保留原异常，避免重复发送 error。
            await emit("finished")
            return result
        finally:
            _managed_call.reset(token)

    return run
