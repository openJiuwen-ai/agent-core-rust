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
import json
import math
import os
import re
from collections.abc import AsyncIterator, Callable
from typing import Any

from .._types import _config_bool, jsonable, new_card_id
from ..common import BaseError
from .types import ToolInfo, ToolOutput

DEFAULT_TOOL_TIMEOUT_S = float(os.getenv("DEFAULT_TOOL_CALL_TIMEOUT", "300"))
HARD_CAP_TOOL_TIMEOUT_S = float(os.getenv("MAX_TOOL_CALL_TIMEOUT_HARD_LIMIT", "3600"))
_UNSET = object()
_EMPTY_SUCCESS = "Tool succeeded with empty output."
_EMPTY_FAILURE = "Tool failed without an error message."

__all__ = ["LocalFunction", "Tool", "ToolCard", "ToolExposure", "ValidationError", "render_tool_output"]


def _payload_text(data: Any) -> str:
    if isinstance(data, dict) and "content" in data:
        data = data["content"]
    if data is None:
        return ""
    if isinstance(data, str):
        return data
    return json.dumps(jsonable(data), ensure_ascii=False, default=str)


def render_tool_output(output: ToolOutput) -> str:
    """将工具输出转成给模型的文本，空输出仍保留执行状态。"""
    if not output.success and output.error and output.error.strip():
        return output.error
    text = _payload_text(output.data)
    if output.success:
        return text if text.strip() else _EMPTY_SUCCESS
    return f"{_EMPTY_FAILURE}\n{text}" if text.strip() else _EMPTY_FAILURE


def _default_tool_text(output: Any) -> str:
    if isinstance(output, dict) and isinstance(output.get("multimodal"), list):
        return _payload_text({k: v for k, v in output.items() if k != "multimodal"}) or _EMPTY_SUCCESS
    if isinstance(output, ToolOutput):
        return render_tool_output(output)
    # 兼容只实现了 success/data/error 属性的旧工具结果。
    if getattr(output, "success", None) is False and getattr(output, "error", None):
        return str(output.error)
    data = getattr(output, "data", None)
    if isinstance(data, dict) and "content" in data:
        return _payload_text(data) or _EMPTY_SUCCESS
    return str(output)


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

    绑定层将秒级超时换算成毫秒，并将 parallel_safe 映射到运行时调度选项。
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
        "_call_timeout",
        "model_fields_set",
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
        parallel_safe: bool | None = None,
        stateless: bool = False,
        idempotent: bool = False,
        call_timeout: float | None = _UNSET,
        timeout_ms: int | None = None,
    ) -> None:
        self.id = id or new_card_id()
        self.name = name
        self.description = description
        self.exposure = exposure if isinstance(exposure, ToolExposure) else ToolExposure(exposure)
        self.input_params = {} if input_params is None else input_params
        self.properties = dict(properties or {})
        if parallel_safe is None:
            parallel_safe = self.properties.get("parallel_safe")
        self.parallel_safe = True if parallel_safe is None else _config_bool(parallel_safe, "parallel_safe")
        self.stateless = _config_bool(stateless, "stateless")
        self.idempotent = _config_bool(idempotent, "idempotent")
        self.timeout_ms = timeout_ms
        self.model_fields_set = set()
        self._call_timeout = DEFAULT_TOOL_TIMEOUT_S
        if call_timeout is not _UNSET:
            self.call_timeout = call_timeout

    @property
    def call_timeout(self) -> float | None:
        """单次调用的秒数。显式 None 只使用框架的兜底超时。"""
        return self._call_timeout

    @call_timeout.setter
    def call_timeout(self, seconds: float | None) -> None:
        if seconds is not None:
            seconds = float(seconds)
            if not math.isfinite(seconds) or seconds <= 0:
                raise ValueError("call_timeout must be positive and finite or None")
        self._call_timeout = seconds
        self.model_fields_set.add("call_timeout")

    def resolve_call_timeout(self) -> float | None:
        """优先使用显式秒数，兼容旧版毫秒配置和 resilience.timeout_s。"""
        if "call_timeout" in self.model_fields_set:
            return self.call_timeout
        if self.timeout_ms is not None:
            return min(self.timeout_ms / 1000, HARD_CAP_TOOL_TIMEOUT_S) if self.timeout_ms > 0 else None
        resilience = self.properties.get("resilience")
        if not isinstance(resilience, dict) or "timeout_s" not in resilience:
            return DEFAULT_TOOL_TIMEOUT_S
        raw = resilience["timeout_s"]
        if raw is None:
            return None
        try:
            seconds = float(raw)
        except (TypeError, ValueError):
            return DEFAULT_TOOL_TIMEOUT_S
        return seconds if math.isfinite(seconds) and seconds > 0 else None

    def resolve_timeout_seconds(self) -> float:
        """得到包含框架兜底在内的实际等待时间。"""
        seconds = self.resolve_call_timeout()
        return HARD_CAP_TOOL_TIMEOUT_S if seconds is None else seconds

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
            "parallel_safe": _config_bool(self.parallel_safe, "parallel_safe"),
        }
        if "call_timeout" in self.model_fields_set:
            wire["call_timeout"] = self.call_timeout
        if (
            self.timeout_ms is not None
            or "call_timeout" in self.model_fields_set
            or "resilience" in self.properties
            or DEFAULT_TOOL_TIMEOUT_S != 300
        ):
            # 向上取整，避免低于一毫秒的预算被误读成禁用超时。
            wire["timeout_ms"] = math.ceil(self.resolve_timeout_seconds() * 1000)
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
            parallel_safe=source.get("parallel_safe"),
            stateless=source.get("stateless", False),
            idempotent=source.get("idempotent", False),
            call_timeout=source.get("call_timeout", _UNSET),
            timeout_ms=None if "call_timeout" in source else source.get("timeout_ms"),
        )

    def model_dump(self) -> dict:
        return {
            **({"call_timeout": self.call_timeout} if "call_timeout" in self.model_fields_set else {}),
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

    def tool_info(self) -> ToolInfo:
        """OpenAI `tools` 条目形状（与 core `ToolCard::tool_info` 一致）。"""
        name = self.name.strip() or self.id
        return ToolInfo(name=name, description=self.description, parameters=jsonable(self.input_params))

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
        return _config_bool(self._card.parallel_safe, "parallel_safe")

    def get_call_timeout(self, inputs: Any, *, default_timeout: float) -> float:
        """子类可按本次输入调整工具预算（秒）。"""
        return default_timeout

    def render_for_llm(self, output: Any) -> str:
        """生成模型可读的工具结果；原始对象仍交给回调。"""
        return _default_tool_text(output)

    @abc.abstractmethod
    async def invoke(self, inputs: dict, **kwargs: Any) -> Any:
        """执行工具并返回结果（通常是 `ToolOutput`）。"""

    @abc.abstractmethod
    def stream(self, inputs: dict, **kwargs: Any) -> AsyncIterator[Any]:
        """流式执行；实现必须是 async generator。"""


class LocalFunction(Tool):
    """把普通可调用对象包装成工具。

    `invoke` 按 openjiuwen 约定用 `func(**inputs)` 调用（按签名解包），并支持
    async handler。`render` 只影响发给模型的消息。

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

    def render_for_llm(self, output: Any) -> str:
        """有自定义渲染函数时将原始结果交给该函数。"""
        return super().render_for_llm(output) if self._render is None else self._render(output)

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


def _tool_call_timeout(tool, inputs, card: ToolCard) -> float:
    """按本次实参计算预算，直调和 Rust 托管执行共用同一套限制。"""
    configured = card.resolve_call_timeout()
    budget = HARD_CAP_TOOL_TIMEOUT_S if configured is None else configured
    hook = getattr(tool, "get_call_timeout", None)
    if not callable(hook):
        return budget
    try:
        timeout = hook(inputs, default_timeout=budget)
        if isinstance(timeout, bool) or not isinstance(timeout, (int, float)):
            return budget
        if not math.isfinite(timeout) or timeout <= 0:
            raise ValueError("tool call timeout must be positive and finite")
        explicit = "call_timeout" in card.model_fields_set
        if configured is None or (explicit and card.name not in {"task_tool", "subagent_wait"}):
            return min(timeout, budget)
        return timeout
    except Exception as exc:
        exc._ojw_dispatched = False
        exc._ojw_tool_stage = "validation"
        raise


def _timeout_resolver(tool):
    """普通工具使用 Core 固定预算。自定义钩子在调用方事件循环执行。"""
    hook = getattr(tool, "get_call_timeout", None)
    if not callable(hook) or getattr(hook, "__func__", None) is Tool.get_call_timeout:
        return None
    card = getattr(tool, "card", None)
    if not isinstance(card, ToolCard):
        # 与 PyToolBridge 的卡片读取入口一致，兼容 JSON 文本和旧版 Rust 卡片。
        card = ToolCard.from_wire(json.loads(card) if isinstance(card, str) else jsonable(card))

    async def resolve(payload):
        return _tool_call_timeout(tool, payload, card)

    return resolve


def _managed_invoke(invoke):
    try:
        inspect.signature(invoke).bind({}, session=None)
    except (TypeError, ValueError):
        accepts_session = False
    else:
        accepts_session = True

    tool = getattr(invoke, "__self__", None)
    card = getattr(tool, "card", None)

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

    async def run(payload, ctx=None):
        kwargs = {"session": getattr(ctx, "session", None)} if accepts_session else {}
        token = _managed_call.set(True)
        try:
            # 超时可能来自外层 Tokio 或 asyncio，取消协程时不能靠捕获异常推断执行阶段。
            if ctx is not None:
                ctx._tool_stage = "runner_started"
            await emit("started")
            if ctx is not None:
                ctx._tool_stage = "execution"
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
            if ctx is not None:
                ctx._tool_stage = "runner_finished"
                ctx._tool_renderer = getattr(tool, "render_for_llm", None)
            await emit("finished")
            return result
        finally:
            _managed_call.reset(token)

    return run
