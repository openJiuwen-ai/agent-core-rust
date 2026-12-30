"""模型与消息类型（对齐 openjiuwen `core.foundation.llm.schema`）。

wire 形状以 core 为准（`crates/core/src/models/`）：

- core `BaseMessage` 是扁平结构（role / content / name / tool_call_id /
  tool_calls / reasoning_content / metadata），`ToolMessage.tool_call_id` 必填；
- core `ToolCall.arguments` 是 `String`，Python 侧传 dict 时在 `to_wire()` 归一
  为 JSON 字符串；
- core `AssistantMessageChunk.content` 是 `Option<String>`，不接受 list；
- core `ModelClientConfig` / `ModelRequestConfig` 的 `client_id` /
  `client_provider` / `api_key` / `api_base` 没有 `#[serde(default)]`，
  `None` 必须归一成 `""`；未知键通过 `#[serde(flatten)]` 拍平到顶层。
"""

from __future__ import annotations

import dataclasses
import enum
import json
import math
import uuid
from collections.abc import Callable
from typing import Any

from .._types import _config_bool, jsonable
from ..common import sanitize_event_for_logging

__all__ = [
    "AssistantMessage",
    "AssistantMessageChunk",
    "KVCacheExtensionConfig",
    "LLMApiMode",
    "LLMAuthMode",
    "LLMExtensionsConfig",
    "ProviderType",
    "ResponsesExtensionConfig",
    "ModelClientConfig",
    "ModelRequestConfig",
    "ModelStreamEvent",
    "ModelStreamEventKind",
    "ReferenceStreamContract",
    "SystemMessage",
    "ToolCall",
    "ToolMessage",
    "UsageMetadata",
    "UserMessage",
]


def _arguments_text(arguments: Any) -> str:
    """core `ToolCall.arguments` 是字符串；dict / list 归一为 JSON 文本。"""
    if arguments is None:
        return "{}"
    if isinstance(arguments, str):
        return arguments
    return json.dumps(jsonable(arguments), ensure_ascii=False)


def _tool_calls_wire(tool_calls: Any) -> list[dict] | None:
    if tool_calls is None:
        return None
    return [call.to_wire() if isinstance(call, ToolCall) else jsonable(call) for call in tool_calls]


def _tool_calls_from_wire(raw: Any) -> list[ToolCall] | None:
    if raw is None:
        return None
    return [call if isinstance(call, ToolCall) else ToolCall.from_wire(call) for call in raw]


def _metadata_wire(metadata: Any) -> dict | None:
    if not metadata:
        return None
    return jsonable(metadata)


# ---------------------------------------------------------------- tool call


@dataclasses.dataclass
class ToolCall:
    """模型返回的工具调用（对齐 `llm.schema.tool_call.ToolCall`）。"""

    id: str | None = None
    type: str = "function"
    name: str = ""
    arguments: Any = "{}"
    index: int | None = None
    #: Core ToolCall 无此字段，绑定层通过消息 metadata 保存。
    response_item_id: str | None = None

    def to_wire(self) -> dict:
        """core `ToolCall` 形状（`type` 为 wire 键名）。"""
        wire: dict[str, Any] = {
            "type": self.type,
            "name": self.name,
            "arguments": _arguments_text(self.arguments),
        }
        if self.id is not None:
            wire["id"] = self.id
        if self.index is not None:
            wire["index"] = self.index
        if self.response_item_id is not None:
            wire["response_item_id"] = self.response_item_id
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> ToolCall:
        """从 core wire 字典还原。"""
        if isinstance(data, ToolCall):
            return data
        source = dict(data or {})
        return cls(
            id=source.get("id"),
            type=source.get("type") or source.get("type_") or "function",
            name=source.get("name") or "",
            arguments=source.get("arguments", "{}"),
            index=source.get("index"),
            response_item_id=source.get("response_item_id"),
        )

    def model_dump(self) -> dict:
        return {
            "id": self.id,
            "type": self.type,
            "name": self.name,
            "arguments": self.arguments,
            "index": self.index,
            "response_item_id": self.response_item_id,
        }

    to_dict = model_dump


# ---------------------------------------------------------------- usage


@dataclasses.dataclass
class UsageMetadata:
    """用量与计费信息（core `models::usage::UsageMetadata` + Python 扩展字段）。"""

    code: int = 0
    err_msg: str = ""
    prompt: str = ""
    task_id: str = ""
    model_name: str = ""
    total_latency: float = 0.0
    first_token_time: str = ""
    request_start_time: str = ""
    input_tokens: int = 0
    output_tokens: int = 0
    total_tokens: int = 0
    cache_tokens: int = 0
    reasoning_tokens: int = 0
    input_cost: float = 0.0
    output_cost: float = 0.0
    total_cost: float = 0.0

    def to_wire(self) -> dict:
        """core 字段；`reasoning_tokens` / `*_cost` 是 Python-only，不进 wire。"""
        return {
            "input_tokens": self.input_tokens,
            "output_tokens": self.output_tokens,
            "total_tokens": self.total_tokens,
            "cache_tokens": self.cache_tokens,
            "model_name": self.model_name,
            "code": self.code,
            "err_msg": self.err_msg,
            "prompt": self.prompt,
            "task_id": self.task_id,
            "total_latency": self.total_latency,
            "first_token_time": self.first_token_time,
            "request_start_time": self.request_start_time,
        }

    @classmethod
    def from_wire(cls, data: Any) -> UsageMetadata:
        if isinstance(data, UsageMetadata):
            return data
        source = dict(data or {})
        known = {field.name for field in dataclasses.fields(cls)}
        return cls(**{key: value for key, value in source.items() if key in known})

    def model_dump(self) -> dict:
        return {field.name: getattr(self, field.name) for field in dataclasses.fields(self)}

    to_dict = model_dump


# ---------------------------------------------------------------- messages


@dataclasses.dataclass
class UserMessage:
    """用户消息。"""

    role: str = "user"
    content: Any = ""
    name: str | None = None
    metadata: dict = dataclasses.field(default_factory=dict)

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {"role": self.role, "content": jsonable(self.content)}
        if self.name is not None:
            wire["name"] = self.name
        metadata = _metadata_wire(self.metadata)
        if metadata is not None:
            wire["metadata"] = metadata
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> UserMessage:
        source = dict(data or {})
        return cls(
            role=source.get("role") or "user",
            content=source.get("content", ""),
            name=source.get("name"),
            metadata=dict(source.get("metadata") or {}),
        )

    def model_dump(self) -> dict:
        return {
            "role": self.role,
            "content": self.content,
            "name": self.name,
            "metadata": dict(self.metadata),
        }

    to_dict = model_dump


@dataclasses.dataclass
class SystemMessage:
    """系统消息。"""

    role: str = "system"
    content: Any = ""
    name: str | None = None
    metadata: dict = dataclasses.field(default_factory=dict)

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {"role": self.role, "content": jsonable(self.content)}
        if self.name is not None:
            wire["name"] = self.name
        metadata = _metadata_wire(self.metadata)
        if metadata is not None:
            wire["metadata"] = metadata
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> SystemMessage:
        source = dict(data or {})
        return cls(
            role=source.get("role") or "system",
            content=source.get("content", ""),
            name=source.get("name"),
            metadata=dict(source.get("metadata") or {}),
        )

    def model_dump(self) -> dict:
        return {
            "role": self.role,
            "content": self.content,
            "name": self.name,
            "metadata": dict(self.metadata),
        }

    to_dict = model_dump


@dataclasses.dataclass
class ToolMessage:
    """工具结果消息；core 的 `tool_call_id` 是必填字段。"""

    role: str = "tool"
    content: Any = ""
    tool_call_id: str = ""
    name: str | None = None
    metadata: dict = dataclasses.field(default_factory=dict)

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {
            "role": self.role,
            "content": jsonable(self.content),
            "tool_call_id": self.tool_call_id,
        }
        if self.name is not None:
            wire["name"] = self.name
        metadata = _metadata_wire(self.metadata)
        if metadata is not None:
            wire["metadata"] = metadata
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> ToolMessage:
        source = dict(data or {})
        return cls(
            role=source.get("role") or "tool",
            content=source.get("content", ""),
            tool_call_id=source.get("tool_call_id") or "",
            name=source.get("name"),
            metadata=dict(source.get("metadata") or {}),
        )

    def model_dump(self) -> dict:
        return {
            "role": self.role,
            "content": self.content,
            "name": self.name,
            "metadata": dict(self.metadata),
            "tool_call_id": self.tool_call_id,
        }

    to_dict = model_dump


@dataclasses.dataclass
class AssistantMessage:
    """助手消息（含 tool_calls / reasoning_content / parser_content）。"""

    role: str = "assistant"
    content: Any = ""
    name: str | None = None
    metadata: dict = dataclasses.field(default_factory=dict)
    tool_calls: list[ToolCall] | None = None
    usage_metadata: UsageMetadata | None = None
    finish_reason: str | None = "null"
    parser_content: Any = None
    reasoning_content: str | None = None
    prompt_token_ids: list[int] | None = None
    completion_token_ids: list[int] | None = None
    logprobs: Any = None

    def __post_init__(self) -> None:
        self.tool_calls = _tool_calls_from_wire(self.tool_calls)

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {"role": self.role, "content": jsonable(self.content)}
        if self.name is not None:
            wire["name"] = self.name
        metadata = _metadata_wire(self.metadata)
        if metadata is not None:
            wire["metadata"] = metadata
        tool_calls = _tool_calls_wire(self.tool_calls)
        if tool_calls is not None:
            wire["tool_calls"] = tool_calls
        if self.usage_metadata is not None:
            wire["usage_metadata"] = (
                self.usage_metadata.to_wire()
                if isinstance(self.usage_metadata, UsageMetadata)
                else jsonable(self.usage_metadata)
            )
        # core `chunk.rs::add` 采用「后者胜」，字面量 "null" 会覆盖真实
        # stop / tool_calls；None / "" / "null" 一律视为缺省，不写 wire。
        if self.finish_reason not in (None, "", "null"):
            wire["finish_reason"] = self.finish_reason
        if self.parser_content is not None:
            wire["parser_content"] = jsonable(self.parser_content)
        if self.reasoning_content is not None:
            wire["reasoning_content"] = self.reasoning_content
        if self.prompt_token_ids is not None:
            wire["prompt_token_ids"] = list(self.prompt_token_ids)
        if self.completion_token_ids is not None:
            wire["completion_token_ids"] = list(self.completion_token_ids)
        if self.logprobs is not None:
            wire["logprobs"] = jsonable(self.logprobs)
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> AssistantMessage:
        source = dict(data or {})
        usage = source.get("usage_metadata")
        return cls(
            role=source.get("role") or "assistant",
            content=source.get("content", ""),
            name=source.get("name"),
            metadata=dict(source.get("metadata") or {}),
            tool_calls=source.get("tool_calls"),
            usage_metadata=UsageMetadata.from_wire(usage) if usage is not None else None,
            finish_reason=source.get("finish_reason") or "null",
            parser_content=source.get("parser_content"),
            reasoning_content=source.get("reasoning_content"),
            prompt_token_ids=source.get("prompt_token_ids"),
            completion_token_ids=source.get("completion_token_ids"),
            logprobs=source.get("logprobs"),
        )

    def model_dump(self) -> dict:
        return {
            "role": self.role,
            "content": self.content,
            "name": self.name,
            "metadata": dict(self.metadata),
            "tool_calls": [call.model_dump() for call in self.tool_calls] if self.tool_calls else None,
            "usage_metadata": self.usage_metadata.model_dump() if self.usage_metadata else None,
            "finish_reason": self.finish_reason,
            "parser_content": self.parser_content,
            "reasoning_content": self.reasoning_content,
            "prompt_token_ids": self.prompt_token_ids,
            "completion_token_ids": self.completion_token_ids,
            "logprobs": self.logprobs,
        }

    to_dict = model_dump


@dataclasses.dataclass(frozen=True)
class ReferenceStreamContract:
    """在支持的客户端上使用流式传输完成一次普通 invoke 调用。"""

    observer: Callable[[Any], None] | None = None
    cleanup_timeout: float = 5.0
    first_output_timeout: float | None = dataclasses.field(default=None, kw_only=True)
    idle_timeout: float | None = dataclasses.field(default=None, kw_only=True)

    def __post_init__(self) -> None:
        from ..common import build_error

        def valid(value):
            return type(value) in (int, float) and 0 < value < math.inf

        if (self.observer is not None and not callable(self.observer)) or (
            not valid(self.cleanup_timeout) or self.cleanup_timeout > 5
        ):
            raise build_error("MODEL_CALL_FAILED", msg="Invalid reference stream contract")
        if any(t is not None and not valid(t) for t in (self.first_output_timeout, self.idle_timeout)):
            raise build_error("MODEL_CALL_FAILED", msg="Invalid reference stream watchdog timeout")


class ModelStreamEventKind(str, enum.Enum):
    """支持结构化输出事件的模型客户端可报告的事件类型。"""

    RESPONSE_STARTED = "response_started"
    ITEM_STARTED = "item_started"
    REASONING_DELTA = "reasoning_delta"
    TEXT_DELTA = "text_delta"
    ARGUMENTS_DELTA = "arguments_delta"
    ITEM_DONE = "item_done"
    RESPONSE_DONE = "response_done"
    RESPONSE_FAILED = "response_failed"
    STREAM_INTERRUPTED = "stream_interrupted"
    PROVIDER_EVENT = "provider_event"


@dataclasses.dataclass(frozen=True)
class ModelStreamEvent:
    """附加在 AssistantMessageChunk 上的结构化模型更新。"""

    kind: ModelStreamEventKind
    response_id: str | None = None
    model: str | None = None
    item_id: str | None = None
    item_type: str | None = None
    output_index: int | None = None
    call_id: str | None = None
    name: str | None = None
    tool_call_index: int | None = None
    delta: str = ""
    refusal: bool = False
    part: str | None = None
    part_index: int | None = None
    status: str | None = None
    reason: str | None = None
    message: str | None = None
    open_item_ids: tuple[str, ...] = ()
    event_type: str | None = None
    data: dict[str, Any] | None = None

    def __post_init__(self) -> None:
        object.__setattr__(self, "kind", ModelStreamEventKind(self.kind))
        object.__setattr__(self, "open_item_ids", tuple(self.open_item_ids))

    def model_dump(self) -> dict:
        return dataclasses.asdict(self)


_STREAM_EVENTS_KEY = "_openjiuwen_stream_events"


@dataclasses.dataclass
class AssistantMessageChunk:
    """流式分片；core 的 `content` 是 `Option<String>`，非字符串内容会被拒绝。"""

    role: str = "assistant"
    content: Any = ""
    name: str | None = None
    metadata: dict = dataclasses.field(default_factory=dict)
    tool_calls: list[ToolCall] | None = None
    usage_metadata: UsageMetadata | None = None
    finish_reason: str | None = "null"
    parser_content: Any = None
    reasoning_content: str | None = None
    prompt_token_ids: list[int] | None = None
    completion_token_ids: list[int] | None = None
    logprobs: Any = None
    stream_events: tuple[ModelStreamEvent, ...] = dataclasses.field(default=(), repr=False)

    def __post_init__(self) -> None:
        self.tool_calls = _tool_calls_from_wire(self.tool_calls)
        self.stream_events = tuple(
            ModelStreamEvent(**event) if isinstance(event, dict) else event for event in self.stream_events
        )

    def carries_only_stream_events(self) -> bool:
        """仅包含结构化流事件的分片不参与消息聚合。"""
        return bool(self.stream_events) and all(
            getattr(self, item.name) == getattr(_EMPTY_CHUNK, item.name)
            for item in dataclasses.fields(self) if item.name != "stream_events"
        )

    def carries_output_token(self) -> bool:
        """正文、推理文本或含名称或参数的工具分片才算模型输出。"""
        return bool(self.content or self.reasoning_content or any(
            call.name or call.arguments for call in self.tool_calls or ()
        ))

    def to_wire(self) -> dict:
        if self.content is not None and not isinstance(self.content, str):
            raise ValueError(
                "AssistantMessageChunk.content must be a string or None "
                f"(core field is Option<String>), got {type(self.content).__name__}"
            )
        wire: dict[str, Any] = {"role": self.role, "content": self.content}
        if self.name is not None:
            wire["name"] = self.name
        # Core 的公开分片保持原结构。桥接元数据同时保存调用方已有的同名键。
        metadata = _metadata_wire(self.metadata) or {}
        if self.stream_events or _STREAM_EVENTS_KEY in metadata:
            envelope = {"events": jsonable(self.stream_events)}
            if _STREAM_EVENTS_KEY in metadata:
                envelope["previous"] = metadata[_STREAM_EVENTS_KEY]
            metadata[_STREAM_EVENTS_KEY] = envelope
        if metadata:
            wire["metadata"] = metadata
        tool_calls = _tool_calls_wire(self.tool_calls)
        if tool_calls is not None:
            wire["tool_calls"] = tool_calls
        if self.usage_metadata is not None:
            wire["usage_metadata"] = (
                self.usage_metadata.to_wire()
                if isinstance(self.usage_metadata, UsageMetadata)
                else jsonable(self.usage_metadata)
            )
        # core `chunk.rs::add` 采用「后者胜」，字面量 "null" 会覆盖真实
        # stop / tool_calls；None / "" / "null" 一律视为缺省，不写 wire。
        if self.finish_reason not in (None, "", "null"):
            wire["finish_reason"] = self.finish_reason
        if self.parser_content is not None:
            wire["parser_content"] = jsonable(self.parser_content)
        if self.reasoning_content is not None:
            wire["reasoning_content"] = self.reasoning_content
        if self.prompt_token_ids is not None:
            wire["prompt_token_ids"] = list(self.prompt_token_ids)
        if self.completion_token_ids is not None:
            wire["completion_token_ids"] = list(self.completion_token_ids)
        if self.logprobs is not None:
            wire["logprobs"] = jsonable(self.logprobs)
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> AssistantMessageChunk:
        source = dict(data or {})
        usage = source.get("usage_metadata")
        metadata = dict(source.get("metadata") or {})
        envelope = metadata.get(_STREAM_EVENTS_KEY)
        events = source.get("stream_events") or ()
        if isinstance(envelope, dict) and isinstance(envelope.get("events"), list):
            events = envelope["events"]
            metadata.pop(_STREAM_EVENTS_KEY)
            if "previous" in envelope:
                metadata[_STREAM_EVENTS_KEY] = envelope["previous"]
        return cls(
            role=source.get("role") or "assistant",
            content=source.get("content") if source.get("content") is not None else "",
            name=source.get("name"),
            metadata=metadata,
            stream_events=events,
            tool_calls=source.get("tool_calls"),
            usage_metadata=UsageMetadata.from_wire(usage) if usage is not None else None,
            finish_reason=source.get("finish_reason") or "null",
            parser_content=source.get("parser_content"),
            reasoning_content=source.get("reasoning_content"),
            prompt_token_ids=source.get("prompt_token_ids"),
            completion_token_ids=source.get("completion_token_ids"),
            logprobs=source.get("logprobs"),
        )

    def model_dump(self) -> dict:
        return {
            "role": self.role,
            "content": self.content,
            "name": self.name,
            "metadata": dict(self.metadata),
            "tool_calls": [call.model_dump() for call in self.tool_calls] if self.tool_calls else None,
            "usage_metadata": self.usage_metadata.model_dump() if self.usage_metadata else None,
            "finish_reason": self.finish_reason,
            "parser_content": self.parser_content,
            "reasoning_content": self.reasoning_content,
            "prompt_token_ids": self.prompt_token_ids,
            "completion_token_ids": self.completion_token_ids,
            "logprobs": self.logprobs,
        }

    to_dict = model_dump


_EMPTY_CHUNK = AssistantMessageChunk()


# ---------------------------------------------------------------- configs


class _ExtraConfig:
    """`extra="allow"` 语义的配置基类：未知键既进 `extra` 也可按属性访问。"""

    _KNOWN: tuple[str, ...] = ()

    def __init__(self, **kwargs: Any) -> None:
        self.extra: dict[str, Any] = {}
        for key, value in kwargs.items():
            if key in self._KNOWN:
                setattr(self, key, value)
            else:
                self.extra[key] = value
                setattr(self, key, value)
        for key in self._KNOWN:
            if not hasattr(self, key):
                setattr(self, key, getattr(type(self), key, None))

    def model_dump(self) -> dict:
        document = {key: getattr(self, key) for key in self._KNOWN}
        document.update(self.extra)
        return document

    to_dict = model_dump

    def __repr__(self) -> str:
        # 仅在展示时脱敏，保留 wire 和 model_dump 中发送请求所需的原始配置。
        values = sanitize_event_for_logging(self.model_dump())
        fields = ", ".join(f"{key}={value!r}" for key, value in values.items())
        return f"{type(self).__name__}({fields})"

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, type(self)):
            return NotImplemented
        return self.model_dump() == other.model_dump()


class ProviderType(str, enum.Enum):
    """Python 模型提供方名称。能否调用取决于 Core 和已注册的客户端。"""

    OpenAI = "OpenAI"
    OpenAIAccount = "OpenAIAccount"
    OpenRouter = "OpenRouter"
    Anthropic = "Anthropic"
    SiliconFlow = "SiliconFlow"
    DashScope = "DashScope"
    DeepSeek = "DeepSeek"
    Moonshot = "Moonshot"
    MiniMax = "MiniMax"
    ModelArts = "ModelArts"
    VolcEngine = "VolcEngine"
    Qianfan = "Qianfan"
    Zhipu = "Zhipu"
    MiMo = "MiMo"
    InferenceAffinity = "InferenceAffinity"
    AscendAffinity = "AscendAffinity"
    IntelliRouter = "intelli_router"


_PROVIDER_NAMES = {
    alias.lower(): provider.value for provider in ProviderType for alias in (provider.name, provider.value)
}


class LLMApiMode(str, enum.Enum):
    ChatCompletions = "chat_completions"
    Responses = "responses"
    AnthropicMessages = "anthropic_messages"


class LLMAuthMode(str, enum.Enum):
    ApiKey = "api_key"
    NoneAuth = "none"
    CustomHeaders = "custom_headers"
    OpenAIAccountOAuth = "openai_account_oauth"


@dataclasses.dataclass
class KVCacheExtensionConfig:
    mode: str = "none"
    affinity_field: str = "agent_hint"

    def __post_init__(self):
        if self.mode not in ("none", "affinity"):
            raise ValueError("kv_cache.mode must be none or affinity")

    def model_dump(self):
        return dataclasses.asdict(self)


@dataclasses.dataclass
class ResponsesExtensionConfig:
    """预留的 Responses 配置块，当前不接受自定义字段。"""

    def model_dump(self):
        return {}


@dataclasses.dataclass
class LLMExtensionsConfig:
    """模型客户端扩展配置，由支持相应协议的客户端消费。"""

    prompt_cache: dict = dataclasses.field(default_factory=dict)
    kv_cache: KVCacheExtensionConfig = dataclasses.field(default_factory=KVCacheExtensionConfig)
    response_fields: dict = dataclasses.field(default_factory=dict)
    request_extra_body: dict = dataclasses.field(default_factory=dict)
    responses: ResponsesExtensionConfig = dataclasses.field(default_factory=ResponsesExtensionConfig)

    def __post_init__(self):
        if isinstance(self.kv_cache, dict):
            self.kv_cache = KVCacheExtensionConfig(**self.kv_cache)
        if self.responses is None or isinstance(self.responses, dict):
            self.responses = ResponsesExtensionConfig(**(self.responses or {}))

    def model_dump(self):
        return dataclasses.asdict(self)


class ModelClientConfig(_ExtraConfig):
    """模型客户端配置（对齐 `llm.schema.config.ModelClientConfig`）。

    默认值取 Python openjiuwen 0.1.23（`timeout=360.0` / `max_retries=0` /
    `verify_ssl=True`），与 core 默认值（60.0 / 3 / false）不同，因此
    `to_wire()` 总是显式写出这些字段。

    `use_shared_llm_http_client` / `stream_first_chunk_timeout` /
    `stream_idle_timeout` 保持 Python 顶层参数，由 FFI 映射为 Core 传输策略。
    """

    _KNOWN = (
        "client_id",
        "client_provider",
        "api_key",
        "api_base",
        "timeout",
        "stream_first_chunk_timeout",
        "stream_idle_timeout",
        "max_retries",
        "use_shared_llm_http_client",
        "verify_ssl",
        "ssl_cert",
        "custom_headers",
        "api_mode",
        "auth_mode",
        "endpoint_profile",
        "extensions",
        "legacy_client_provider",
        "intelli_router",
    )

    client_id: str = ""
    client_provider: str = ""
    api_key: str = ""
    api_base: str = ""
    timeout: float = 360.0
    stream_first_chunk_timeout: float | None = 300.0
    stream_idle_timeout: float | None = 180.0
    max_retries: int = 0
    use_shared_llm_http_client: bool = True
    verify_ssl: bool = True
    ssl_cert: str | None = None
    custom_headers: dict | None = None

    api_mode: LLMApiMode | None = None
    auth_mode: LLMAuthMode = LLMAuthMode.ApiKey
    endpoint_profile: str | None = None
    legacy_client_provider: str | None = None
    intelli_router: Any = None

    def __init__(self, **kwargs: Any) -> None:
        # client_id 只生成一次：显式传 None / "" 也归一为稳定 id，
        # 否则每次 to_wire() 都会产生不同 UUID（handler 键与日志都对不上）。
        if not kwargs.get("client_id"):
            kwargs["client_id"] = str(uuid.uuid4())
        # 统一两个入口的请求头，避免切换服务时从 extra 恢复已移除的认证信息。
        if "headers" in kwargs:
            kwargs.setdefault("custom_headers", kwargs.pop("headers"))
        if "client_provider" in kwargs:
            provider = getattr(kwargs["client_provider"], "value", kwargs["client_provider"])
            provider = str(provider or "").strip()
            kwargs["client_provider"] = _PROVIDER_NAMES.get(provider.lower(), provider)
        if kwargs.get("api_mode") is not None:
            kwargs["api_mode"] = LLMApiMode(kwargs["api_mode"])
        if "auth_mode" in kwargs:
            kwargs["auth_mode"] = LLMAuthMode(kwargs["auth_mode"])
        if not kwargs.get("api_base") and kwargs.get("endpoint_profile"):
            endpoint = {"ollama": "http://localhost:11434/v1", "lmstudio": "http://localhost:1234/v1"}
            kwargs["api_base"] = endpoint.get(str(kwargs["endpoint_profile"]).strip().lower(), "")
        extensions = kwargs.get("extensions", {})
        if not isinstance(extensions, LLMExtensionsConfig):
            if hasattr(extensions, "model_dump"):
                extensions = extensions.model_dump()
            kwargs["extensions"] = LLMExtensionsConfig(**extensions)
        for name in ("verify_ssl", "use_shared_llm_http_client"):
            if name in kwargs:
                kwargs[name] = _config_bool(kwargs[name], name)
        for name in ("timeout", "stream_first_chunk_timeout", "stream_idle_timeout"):
            if name not in kwargs or (name != "timeout" and kwargs[name] is None):
                continue
            try:
                seconds = float(kwargs[name])
            except (TypeError, ValueError):
                raise ValueError(f"{name} must be a positive number") from None
            if not math.isfinite(seconds) or seconds <= 0:
                raise ValueError(f"{name} must be a positive number")
            kwargs[name] = seconds
        super().__init__(**kwargs)

    def model_dump(self) -> dict:
        result = super().model_dump()
        result["extensions"] = self.extensions.model_dump()
        return result

    to_dict = model_dump

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {
            "client_id": self.client_id,
            # core 这四个字段没有 `#[serde(default)]`，None 会反序列化失败。
            "client_provider": self.client_provider or "",
            "api_key": self.api_key or "",
            "api_base": self.api_base or "",
            "timeout": float(self.timeout),
            "max_retries": int(self.max_retries),
            "verify_ssl": _config_bool(self.verify_ssl, "verify_ssl"),
            "use_shared_llm_http_client": _config_bool(self.use_shared_llm_http_client, "use_shared_llm_http_client"),
        }
        # 缺省使用上游默认值，显式 None 必须保持禁用，包含往返序列化。
        wire["stream_first_chunk_timeout"] = self.stream_first_chunk_timeout
        wire["stream_idle_timeout"] = self.stream_idle_timeout
        if self.ssl_cert is not None:
            wire["ssl_cert"] = self.ssl_cert
        headers = self.custom_headers
        if headers:
            wire["headers"] = jsonable(headers)
        for key in ("api_mode", "auth_mode", "endpoint_profile", "extensions", "legacy_client_provider", "intelli_router"):
            value = getattr(self, key)
            if value is not None:
                wire[key] = jsonable(value)
        for key, value in self.extra.items():
            if key in wire:
                continue
            wire[key] = jsonable(value)
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> ModelClientConfig:
        if isinstance(data, ModelClientConfig):
            return data
        return cls(**dict(data or {}))


class ModelRequestConfig(_ExtraConfig):
    """模型请求参数（对齐 `llm.schema.config.ModelRequestConfig`）。

    未知键（如 `extra_request_kwargs`）拍平到 wire 顶层，由 core
    `extra_fields`（`#[serde(flatten)]`）透传给 provider。core 的 `stop` 是
    `Option<String>`，传入 list 会明确报错而不是静默丢弃。
    """

    _KNOWN = ("model_name", "temperature", "top_p", "max_tokens", "stop", "context_window", "reasoning")

    model_name: str = ""
    temperature: float | None = None
    top_p: float | None = None
    max_tokens: int | None = None
    stop: str | None = None
    context_window: int | None = None
    reasoning: Any = None

    def __init__(self, **kwargs: Any) -> None:
        if "model" in kwargs:
            kwargs["model_name"] = kwargs.pop("model")
        super().__init__(**kwargs)

    def to_wire(self) -> dict:
        if self.stop is not None and not isinstance(self.stop, str):
            raise ValueError(
                "ModelRequestConfig.stop must be a string or None "
                f"(core field is Option<String>), got {type(self.stop).__name__}"
            )
        wire: dict[str, Any] = {"model_name": self.model_name or ""}
        if self.temperature is not None:
            wire["temperature"] = float(self.temperature)
        if self.top_p is not None:
            wire["top_p"] = float(self.top_p)
        if self.max_tokens is not None:
            wire["max_tokens"] = int(self.max_tokens)
        if self.stop is not None:
            wire["stop"] = self.stop
        # context_window 是上下文元数据，不能透传给模型服务。
        if self.reasoning is not None:
            wire["reasoning"] = jsonable(self.reasoning)
        for key, value in self.extra.items():
            if key in wire:
                continue
            wire[key] = jsonable(value)
        return wire

    @classmethod
    def from_wire(cls, data: Any) -> ModelRequestConfig:
        if isinstance(data, ModelRequestConfig):
            return data
        source = dict(data or {})
        if "model" in source and "model_name" not in source:
            source["model_name"] = source.pop("model")
        return cls(**source)
