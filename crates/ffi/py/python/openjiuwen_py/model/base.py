"""模型门面与自定义客户端基类（对齐 openjiuwen `core.foundation.llm`）。

- `Model`：Python 包装层，`async invoke` / `async stream`，异步调用由 Tokio 执行；per-call override 只传**显式传入**的
  字段（core `merge_request_config` 会无条件采用 override 的 temperature / top_p）。
- `BaseModelClient`：纯 Python 基类，`__init_subclass__` 自动注册到
  core `models-custom` SPI，并把 `llm_<name>` 同步进 `common` 的 client registry
  （对齐 openjiuwen 的 `get_client_registry().list_clients()`）。
"""

from __future__ import annotations

import abc
import asyncio
import inspect
import json
import logging
import threading
from collections.abc import AsyncIterator
from typing import Any

from .._rust import Model as RustModel
from .._rust import clear_model_clients as _rust_clear_model_clients
from .._rust import list_model_clients as _rust_list_model_clients
from .._rust import register_model_client as _rust_register_model_client
from .._rust import resolve_model_client as _rust_resolve_model_client
from .._rust import unregister_model_client as _rust_unregister_model_client
from .types import (
    AssistantMessage,
    AssistantMessageChunk,
    ModelClientConfig,
    ModelRequestConfig,
    ReferenceStreamContract,
    UserMessage,
)

__all__ = [
    "BaseModelClient",
    "Model",
    "RustModel",
    "clear_model_clients",
    "list_model_clients",
    "register_model_client",
    "resolve_model_client",
    "unregister_model_client",
]


def register_model_client(name: str, client: Any, aliases: list[str] | None = None) -> str:
    """注册模型客户端。共享别名归最后注册者，别名不能覆盖其他主名。"""
    return _rust_register_model_client(name, client, aliases)


def unregister_model_client(name: str) -> bool:
    """按主名或当前别名注销模型客户端，保留无关的公共客户端。"""
    return _rust_unregister_model_client(name)


def clear_model_clients() -> int:
    """清空模型路由，返回删除的主名数量。已构造的 Model 仍可用。"""
    return _rust_clear_model_clients()


def list_model_clients() -> list[str]:
    """当前注册的模型客户端主名（排序）。"""
    return _rust_list_model_clients()


def resolve_model_client(provider: str) -> str | None:
    """provider 名 → 路由键（`None` 表示走 core 内置 provider）。"""
    return _rust_resolve_model_client(provider)


class _ClientFactory:
    """并发首次访问只构造一次，失败后允许重试。"""

    def __init__(self, client, model_config, client_config):
        self._client = client
        self._configs = (model_config, client_config)
        self._ready = threading.Condition()
        self._initializing = None
        self._instance = None if isinstance(client, type) else client

    def __call__(self):
        with self._ready:
            while self._initializing is not None:
                if self._initializing == threading.get_ident():
                    raise RuntimeError("recursive model client initialization")
                # Condition.wait 会释放锁和 GIL，构造函数可以继续运行。
                self._ready.wait()
            if self._instance is not None:
                return self._instance
            self._initializing = threading.get_ident()
        instance = None
        try:
            instance = self._construct()
            return instance
        finally:
            with self._ready:
                self._instance = instance
                self._initializing = None
                self._ready.notify_all()

    def _construct(self):
        # 用签名选择参数，避免捕获并掩盖构造器内部的 TypeError。
        try:
            signature = inspect.signature(self._client)
        except (TypeError, ValueError):
            return self._client(*self._configs)
        kwargs = dict(model_config=self._configs[0], model_client_config=self._configs[1])
        for args, options in ((self._configs, {}), ((), kwargs), ((), {})):
            try:
                signature.bind(*args, **options)
            except TypeError:
                continue
            return self._client(*args, **options)
        return self._client(*self._configs)


def _messages_wire(messages: Any) -> list:
    """`str` / 消息对象 / dict 列表 → core `Vec<BaseMessage>` wire。"""
    if isinstance(messages, str):
        return [UserMessage(content=messages).to_wire()]
    wire = []
    for message in messages or []:
        to_wire = getattr(message, "to_wire", None)
        wire.append(to_wire() if callable(to_wire) else message)
    return wire


def _tools_wire(tools: Any) -> list | None:
    """工具对象 / ToolCard / dict → core `ToolInfo` wire。"""
    if tools is None:
        return None
    wire = []
    for tool in tools:
        card = getattr(tool, "card", None)
        if card is not None and hasattr(card, "tool_info"):
            wire.append(card.tool_info())
            continue
        tool_info = getattr(tool, "tool_info", None)
        if callable(tool_info):
            wire.append(tool_info())
            continue
        wire.append(tool)
    return wire


def _explicit_overrides(**kwargs: Any) -> dict | None:
    """只保留显式传入（非 `None`）的字段。"""
    overrides = {key: value for key, value in kwargs.items() if value is not None}
    return overrides or None


def _client_config_of(config: Any) -> Any:
    """客户端配置优先使用显式的 `to_wire`，其余结构化输入按本包配置归一。

    `from_wire` 负责补 `client_id`、把 `custom_headers` 映成 Core 的 `headers`，
    并将流式超时和连接池选项作为独立的客户端配置传给 Core。
    """
    if isinstance(config, ModelClientConfig):
        return config
    if isinstance(config, str):
        return ModelClientConfig.from_wire(json.loads(config))
    if isinstance(config, dict):
        return ModelClientConfig.from_wire(config)
    if not callable(getattr(config, "to_wire", None)):
        dump = getattr(config, "model_dump", None)
        if callable(dump):
            return ModelClientConfig.from_wire(dump())
    return config


def _request_config_of(config: Any) -> Any:
    """可选请求配置沿用旧入口语义，空串和纯空白文本等同于省略。"""
    if config is None or isinstance(config, ModelRequestConfig):
        return config
    if isinstance(config, str):
        if not config.strip():
            return None
        return ModelRequestConfig.from_wire(json.loads(config))
    if isinstance(config, dict):
        return ModelRequestConfig.from_wire(config)
    return config


class Model:
    """openjiuwen `Model` 语义的 Python 门面。

    `model_client_config` / `model_config` 接受配置对象、dict 或 JSON 文本；后两者
    会先过 `ModelClientConfig.from_wire` / `ModelRequestConfig.from_wire` 归一（补
    `client_id`、映射 `custom_headers`、拦住 core 没有的字段），再交给 Rust。

    `invoke` 可用 `output_parser` 将解析结果写入 `parser_content`。`stream` 的
    `timeout` 是**整条流的超时预算**（每片分段取用时扣除已消耗时间，超出后关闭
    流并抛 `asyncio.TimeoutError`）。
    """

    def __init__(
        self,
        model_client_config: Any = None,
        model_config: Any = None,
        *,
        client_config: Any = None,
        **kwargs: Any,
    ) -> None:
        if kwargs:
            raise TypeError(
                "Model() got unexpected keyword argument(s): "
                + ", ".join(sorted(kwargs))
            )
        client = model_client_config if model_client_config is not None else client_config
        if client is None:
            raise ValueError("Model requires model_client_config")
        client = _client_config_of(client)
        model_config = _request_config_of(model_config)
        self._model_client_config = client
        self._model_config = model_config
        self._inner = RustModel(client, model_config)
        self._model_name = _model_name_of(model_config)

    @classmethod
    def from_config(cls, client_config_json: str, model_config_json: str | None = None) -> Model:
        """兼容旧入口：JSON 文本配置（同样过 `from_wire` 归一）。"""
        instance = cls.__new__(cls)
        instance._model_client_config = _client_config_of(client_config_json)
        instance._model_config = _request_config_of(model_config_json)
        instance._inner = RustModel(instance._model_client_config, instance._model_config)
        instance._model_name = _model_name_of(instance._model_config)
        return instance

    @property
    def _client(self) -> Any:
        resolved = self._inner.client
        return resolved if resolved is not None else self._inner

    @property
    def model_client_config(self) -> Any:
        return self._model_client_config

    @property
    def model_config(self) -> Any:
        return self._model_config

    def _overrides(
        self,
        *,
        model: str | None,
        temperature: float | None,
        top_p: float | None,
        max_tokens: int | None,
        stop: str | None,
        extra: dict,
    ) -> dict | None:
        overrides = _explicit_overrides(
            temperature=temperature,
            top_p=top_p,
            max_tokens=max_tokens,
            stop=stop,
            **extra,
        )
        if model is not None:
            overrides = dict(overrides or {})
            overrides["model_name"] = model
        return overrides

    def supports_reference_streaming(self) -> bool:
        """当前客户端是否能在一次 invoke 中通过流式传输提供观测事件。"""
        supports = getattr(self._client, "supports_reference_streaming", None)
        return callable(supports) and bool(supports())

    def _gives_stream_events(self) -> bool:
        supports = getattr(self._client, "supports_stream_events", None)
        if callable(supports) and supports():
            return True
        if not getattr(self, "_stream_events_warned", False):
            logging.getLogger(__name__).warning("stream_events=True ignored by this model client")
            self._stream_events_warned = True
        return False

    async def invoke(
        self,
        messages: Any,
        *,
        tools: Any = None,
        temperature: float | None = None,
        top_p: float | None = None,
        max_tokens: int | None = None,
        stop: str | None = None,
        model: str | None = None,
        output_parser: Any = None,
        timeout: float | None = None,
        reference_stream_contract: ReferenceStreamContract | None = None,
        **kwargs: Any,
    ) -> AssistantMessage:
        """非流式调用，返回 `AssistantMessage`（支持 `output_parser` 解析写回 `parser_content`）。"""
        kwargs.pop("stream_events", None)
        if reference_stream_contract is not None:
            if not isinstance(reference_stream_contract, ReferenceStreamContract) or not self.supports_reference_streaming():
                from ..common import build_error

                raise build_error("MODEL_CALL_FAILED", msg="Reference streaming is unsupported by this client")
            # 观察回调必须保留 Python 对象身份，不能序列化进提供方请求。
            return await self._client.invoke(
                messages=messages, tools=tools, temperature=temperature, top_p=top_p, max_tokens=max_tokens,
                stop=stop, model=model, output_parser=output_parser, timeout=timeout,
                reference_stream_contract=reference_stream_contract, **kwargs,
            )
        parse_fn = None
        if output_parser is not None:
            parse_fn = getattr(output_parser, "parse", None)
            if not callable(parse_fn):
                parse_fn = output_parser
            if not callable(parse_fn):
                raise TypeError("output_parser must be callable or provide parse(text)")
        overrides = self._overrides(
            model=model,
            temperature=temperature,
            top_p=top_p,
            max_tokens=max_tokens,
            stop=stop,
            extra=kwargs,
        )
        payload = await self._inner.invoke_messages(
            model or self._model_name,
            _messages_wire(messages),
            _tools_wire(tools),
            overrides,
            timeout,
            as_async=True,
        )
        message = AssistantMessage.from_wire(payload)
        if parse_fn is not None:
            text = message.content if isinstance(message.content, str) else json.dumps(
                message.content, ensure_ascii=False
            )
            parsed = parse_fn(text)
            if inspect.isawaitable(parsed):
                parsed = await parsed
            message.parser_content = parsed
        return message

    async def stream(
        self,
        messages: Any,
        *,
        tools: Any = None,
        temperature: float | None = None,
        top_p: float | None = None,
        max_tokens: int | None = None,
        stop: str | None = None,
        model: str | None = None,
        output_parser: Any = None,
        timeout: float | None = None,
        stream_events: bool = False,
        **kwargs: Any,
    ) -> AsyncIterator[AssistantMessageChunk]:
        """流式调用；分片在 Tokio 上拉取，不阻塞事件循环。

        `timeout` 是整条流的预算（秒）：超出后关闭 core 流并抛
        `asyncio.TimeoutError`，不会让后台拉取任务带着 caller loop 对象泄漏。
        """
        del output_parser
        if stream_events and self._gives_stream_events():
            kwargs["stream_events"] = True
        overrides = self._overrides(
            model=model,
            temperature=temperature,
            top_p=top_p,
            max_tokens=max_tokens,
            stop=stop,
            extra=kwargs,
        )
        deadline = None if timeout is None else asyncio.get_running_loop().time() + timeout
        handle = self._inner.stream_messages(
            model or self._model_name,
            _messages_wire(messages),
            _tools_wire(tools),
            overrides,
        )
        try:
            while True:
                if deadline is None:
                    chunk = await handle.next_chunk(as_async=True)
                else:
                    remaining = deadline - asyncio.get_running_loop().time()
                    if remaining <= 0:
                        raise asyncio.TimeoutError(
                            f"model stream timed out after {timeout}s"
                        )
                    chunk = await asyncio.wait_for(handle.next_chunk(as_async=True), remaining)
                if chunk is None:
                    break
                yield AssistantMessageChunk.from_wire(chunk)
        finally:
            # 提前 break / aclose / GC 都要释放 core 流：core `CallGuard::drop` 会
            # 调用 `CustomModelHandler::cancel(call_id)`，绑定层据此 abort 后台任务。
            close = getattr(handle, "close", None)
            if callable(close):
                close()


def build_sync_model(client_config: Any, model_config: Any = None) -> RustModel:
    """`init_model` / `create_model_client` 的实现：JSON / dict / 对象 → `RustModel`。

    JSON / dict 先过 `from_wire` 归一（补 `client_id`、映射 `custom_headers` 等），
    再把归一后的对象交给 Rust，避免同一个配置在两条入口上有两套语义。
    """
    return RustModel(_client_config_of(client_config), _request_config_of(model_config))


def _model_name_of(model_config: Any) -> str:
    if model_config is None:
        return ""
    name = getattr(model_config, "model_name", None)
    if name is None and isinstance(model_config, dict):
        name = model_config.get("model_name") or model_config.get("model")
    return str(name or "")


class BaseModelClient(abc.ABC):
    """自定义模型客户端基类。

    子类设置 `__client_name__` / `__client_type__` 后，定义类时自动注册
    `llm_<name>`（并以 `<name>` 作为 provider 别名），同时同步进
    `openjiuwen_py.common.get_client_registry()`。
    """

    __client_name__: str = ""
    __client_type__: str = "llm"

    def __init__(self, model_config: Any = None, model_client_config: Any = None, **kwargs: Any) -> None:
        self.model_config = model_config
        self.model_client_config = model_client_config

    def __init_subclass__(cls, **kwargs: Any) -> None:
        super().__init_subclass__(**kwargs)
        name = getattr(cls, "__client_name__", "")
        if not name:
            return
        registry_name = f"{getattr(cls, '__client_type__', 'llm')}_{name}"
        register_model_client(registry_name, cls, [name])

    def get_client_name(self) -> str:
        return f"{self.__client_type__}_{self.__client_name__}"

    @abc.abstractmethod
    async def invoke(
        self,
        messages: Any,
        *,
        tools: Any = None,
        temperature: float | None = None,
        top_p: float | None = None,
        model: str | None = None,
        max_tokens: int | None = None,
        stop: str | None = None,
        output_parser: Any = None,
        timeout: float | None = None,
        **kwargs: Any,
    ) -> AssistantMessage:
        """非流式调用。"""

    async def stream(self, messages: Any, **kwargs: Any) -> AsyncIterator[AssistantMessageChunk]:
        """默认把 `invoke` 结果作为单个分片；需要真流时覆写。"""
        message = await self.invoke(messages, **kwargs)
        content = message.content
        if content is not None and not isinstance(content, str):
            content = json.dumps(content, ensure_ascii=False)
        yield AssistantMessageChunk(
            content=content if content is not None else "",
            name=message.name,
            metadata=message.metadata,
            tool_calls=message.tool_calls,
            finish_reason=message.finish_reason,
            reasoning_content=message.reasoning_content,
            usage_metadata=message.usage_metadata,
        )
