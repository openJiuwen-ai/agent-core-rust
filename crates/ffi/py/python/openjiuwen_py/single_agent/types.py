"""单智能体侧类型：AgentCard、回调事件与事件载荷（对齐 `single_agent.rail.base`）。

core 侧对应（`crates/core/src/agent_base/rail/`）：

- `AgentCallbackEvent` 有 11 个变体，serde wire 名是 Rust 变体名（PascalCase）；
  Python openjiuwen 另有 3 个 core 没有的事件（`after_react_iteration` /
  `on_user_message` / `before_steering_drain`），它们只在 Python 侧派发；
- core 的 `InvokeInputs` / `ModelCallInputs` / `ToolCallInputs` 字段**没有**
  `#[serde(default)]`，`to_wire()` 必须把每个键都写出来（缺省用 `null`）；
- 事件载荷是可变对象（rail 会原地改 `tool_result` / `messages` / `response`），
  因此 `to_wire()` 每次按当前属性重新生成。
"""

from __future__ import annotations

import dataclasses
import enum
from typing import Any

from .._types import jsonable, new_card_id
from ..model.types import ToolMessage

__all__ = [
    "AgentCallbackEvent",
    "AgentCard",
    "InvokeInputs",
    "ModelCallInputs",
    "ToolCallInputs",
]


# ---------------------------------------------------------------- agent card


@dataclasses.dataclass
class AgentCard:
    """智能体卡片（core `agent_base::agent_card::AgentCard`）。"""

    id: str = dataclasses.field(default_factory=new_card_id)
    name: str = ""
    description: str = ""
    input_params: Any = None
    output_params: Any = None
    #: Python-only：core `AgentCard` 无此字段，仅保留在 Python 对象上。
    interface_url: str | None = None

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {
            "id": self.id or "",
            "name": self.name,
            "description": self.description,
        }
        if self.input_params is not None:
            wire["input_params"] = jsonable(self.input_params)
        if self.output_params is not None:
            wire["output_params"] = jsonable(self.output_params)
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> AgentCard:
        if isinstance(data, AgentCard):
            return data
        source = dict(data or {})
        known = {field.name for field in dataclasses.fields(cls)}
        return cls(**{key: value for key, value in source.items() if key in known})

    def model_dump(self) -> dict:
        return {field.name: getattr(self, field.name) for field in dataclasses.fields(self)}

    to_dict = model_dump


# ---------------------------------------------------------------- events


class AgentCallbackEvent(str, enum.Enum):
    """回调事件。

    成员值是 Python 侧钩子方法名，并继承 `str`（对齐 openjiuwen 的
    `class AgentCallbackEvent(str, Enum)`）：`event == "before_tool_call"`、
    `json.dumps(event)`、`"%s" % event` 的行为与上游一致。

    `core_name` 给出 core 变体名，`None` 表示 core 没有对应事件（只在 Python 侧
    派发）；`hook_name` 是派发时读取的钩子方法名（等于成员值）。
    """

    BEFORE_INVOKE = "before_invoke"
    AFTER_INVOKE = "after_invoke"
    BEFORE_TASK_ITERATION = "before_task_iteration"
    AFTER_TASK_ITERATION = "after_task_iteration"
    AFTER_REACT_ITERATION = "after_react_iteration"
    ON_USER_MESSAGE = "on_user_message"
    BEFORE_STEERING_DRAIN = "before_steering_drain"
    BEFORE_MODEL_CALL = "before_model_call"
    AFTER_MODEL_CALL = "after_model_call"
    ON_MODEL_EXCEPTION = "on_model_exception"
    BEFORE_TOOL_CALL = "before_tool_call"
    AFTER_TOOL_CALL = "after_tool_call"
    ON_TOOL_EXCEPTION = "on_tool_exception"
    #: core 独有：结果已最终确定后的回调（core `InvokeCompleted`）。
    INVOKE_COMPLETED = "on_invoke_completed"

    @property
    def core_name(self) -> str | None:
        """core `AgentCallbackEvent` 的 serde 变体名；core 没有该事件时为 `None`。"""
        return _CORE_NAMES.get(self)

    @property
    def hook_name(self) -> str:
        """Python 侧钩子方法名（等于成员值）。"""
        return self.value

    @classmethod
    def from_core_name(cls, name: str | None) -> AgentCallbackEvent | None:
        """按 core 变体名还原事件；未知 / `None` 返回 `None`。"""
        if not name:
            return None
        return _FROM_CORE_NAMES.get(name)


_CORE_NAMES: dict[AgentCallbackEvent, str] = {
    AgentCallbackEvent.BEFORE_INVOKE: "BeforeInvoke",
    AgentCallbackEvent.AFTER_INVOKE: "AfterInvoke",
    AgentCallbackEvent.BEFORE_TASK_ITERATION: "BeforeTaskIteration",
    AgentCallbackEvent.AFTER_TASK_ITERATION: "AfterTaskIteration",
    AgentCallbackEvent.BEFORE_MODEL_CALL: "BeforeModelCall",
    AgentCallbackEvent.AFTER_MODEL_CALL: "AfterModelCall",
    AgentCallbackEvent.ON_MODEL_EXCEPTION: "OnModelException",
    AgentCallbackEvent.BEFORE_TOOL_CALL: "BeforeToolCall",
    AgentCallbackEvent.AFTER_TOOL_CALL: "AfterToolCall",
    AgentCallbackEvent.ON_TOOL_EXCEPTION: "OnToolException",
    AgentCallbackEvent.INVOKE_COMPLETED: "InvokeCompleted",
}

_FROM_CORE_NAMES: dict[str, AgentCallbackEvent] = {
    name: event for event, name in _CORE_NAMES.items()
}

#: core 没有对应事件、只在 Python 侧派发的成员。
PYTHON_ONLY_EVENTS = frozenset(
    {
        AgentCallbackEvent.AFTER_REACT_ITERATION,
        AgentCallbackEvent.ON_USER_MESSAGE,
        AgentCallbackEvent.BEFORE_STEERING_DRAIN,
    }
)


# ---------------------------------------------------------------- inputs


class _EventInputs:
    """事件载荷基类：可变属性 + 按需生成 wire。"""

    _FIELDS: tuple[str, ...] = ()

    def model_dump(self) -> dict:
        return {name: getattr(self, name) for name in self._FIELDS}

    to_dict = model_dump

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, type(self)):
            return NotImplemented
        return self.model_dump() == other.model_dump()

    def __repr__(self) -> str:
        fields = ", ".join(f"{name}={getattr(self, name)!r}" for name in self._FIELDS)
        return f"{type(self).__name__}({fields})"


class InvokeInputs(_EventInputs):
    """BEFORE/AFTER_INVOKE 载荷。

    core 的 `query` 是 `Option<String>`，非字符串 query（`InteractiveInput` 等）
    走 `query_payload`。
    """

    _FIELDS = ("query", "conversation_id", "result", "run_kind", "run_context", "parent_session_id")

    def __init__(
        self,
        query: Any = None,
        conversation_id: str | None = None,
        result: dict | None = None,
        run_kind: Any = None,
        run_context: Any = None,
        parent_session_id: str | None = None,
    ) -> None:
        self.query = query
        self.conversation_id = conversation_id
        self.result = result
        self.run_kind = run_kind
        self.run_context = run_context
        self.parent_session_id = parent_session_id

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {
            # core 这三个字段没有 `#[serde(default)]`，必须显式写出。
            "query": self.query if isinstance(self.query, str) else None,
            "conversation_id": self.conversation_id,
            "result": jsonable(self.result) if self.result is not None else None,
        }
        if self.query is not None and not isinstance(self.query, str):
            wire["query_payload"] = jsonable(self.query)
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> InvokeInputs:
        if isinstance(data, InvokeInputs):
            return data
        source = dict(data or {})
        query = source.get("query")
        if query is None and source.get("query_payload") is not None:
            query = source["query_payload"]
        return cls(
            query=query,
            conversation_id=source.get("conversation_id"),
            result=source.get("result"),
            run_kind=source.get("run_kind"),
            run_context=source.get("run_context"),
            parent_session_id=source.get("parent_session_id"),
        )


class ModelCallInputs(_EventInputs):
    """BEFORE/AFTER_MODEL_CALL 载荷。"""

    _FIELDS = ("messages", "tools", "model_context", "response")

    def __init__(
        self,
        messages: list | None = None,
        tools: list | None = None,
        model_context: Any = None,
        response: Any = None,
    ) -> None:
        self.messages = list(messages or [])
        self.tools = tools
        self.model_context = model_context
        self.response = response

    def to_wire(self) -> dict:
        return {
            "messages": [jsonable(message) for message in self.messages],
            "tools": [jsonable(tool) for tool in self.tools] if self.tools is not None else None,
            "model_context": jsonable(self.model_context) if self.model_context is not None else None,
            "response": jsonable(self.response) if self.response is not None else None,
        }

    @classmethod
    def from_wire(cls, data: Any) -> ModelCallInputs:
        if isinstance(data, ModelCallInputs):
            return data
        source = dict(data or {})
        return cls(
            messages=source.get("messages") or [],
            tools=source.get("tools"),
            model_context=source.get("model_context"),
            response=source.get("response"),
        )


class ToolCallInputs(_EventInputs):
    """BEFORE/AFTER_TOOL_CALL / ON_TOOL_EXCEPTION 载荷。

    rail 会原地改写 `tool_result` / `tool_msg`，`to_wire()` 每次按当前属性生成。
    """

    _FIELDS = ("tool_call", "tool_name", "tool_args", "tool_result", "tool_msg")

    def __init__(
        self,
        tool_call: Any = None,
        tool_name: str = "",
        tool_args: Any = None,
        tool_result: Any = None,
        tool_msg: Any = None,
    ) -> None:
        self.tool_call = tool_call
        self.tool_name = tool_name
        self.tool_args = tool_args
        self.tool_result = tool_result
        self.tool_msg = tool_msg

    def to_wire(self) -> dict:
        return {
            "tool_call": jsonable(self.tool_call) if self.tool_call is not None else None,
            "tool_name": self.tool_name or "",
            "tool_args": jsonable(self.tool_args) if self.tool_args is not None else None,
            "tool_result": jsonable(self.tool_result) if self.tool_result is not None else None,
            "tool_msg": jsonable(self.tool_msg) if self.tool_msg is not None else None,
        }

    @classmethod
    def from_wire(cls, data: Any) -> ToolCallInputs:
        if isinstance(data, ToolCallInputs):
            return data
        source = dict(data or {})
        message = source.get("tool_msg")
        return cls(
            tool_call=source.get("tool_call"),
            tool_name=source.get("tool_name") or "",
            tool_args=source.get("tool_args"),
            tool_result=source.get("tool_result"),
            tool_msg=ToolMessage.from_wire(message) if isinstance(message, dict) else message,
        )
