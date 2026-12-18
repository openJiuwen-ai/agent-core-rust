"""常驻有状态 `ReActAgent`、`ReActAgentConfig` 与 `AbilityManager` Python 门面。

对齐 `openjiuwen.core.single_agent` 契约：
- `ReActAgentConfig`：完整字段与链式 `configure_*` 方法，Python FFI 侧 `parallel_tool_calls` 默认 `True`；
- `AbilityManager`：按实例隔离工具注册表（禁用全局回退），`execute()` 走对齐后的 `@rail` 与超时契约；
- `ReActAgent`：封装常驻 `RustReActAgent`，支持 `add_prompt_builder_section(..., None)` 移除 section、
  `register_rail` / `unregister_rail` / `close` 资源回滚与清理，以及原生协程 `invoke` / `stream`。
"""

from __future__ import annotations

import asyncio
import contextvars
import inspect
import json
import logging
import os
import uuid
from collections.abc import AsyncIterator, Iterable
from copy import copy
from typing import Any

from .._rust import RustReActAgent
from .._types import jsonable
from ..model.types import ModelClientConfig, ModelRequestConfig, ToolCall, ToolMessage, _ExtraConfig
from ..session import OutputSchema, StreamMode
from ..tool.base import DEFAULT_TOOL_TIMEOUT_S, Tool, ToolCard, _managed_invoke
from .callbacks import (
    AgentCallbackContext,
    AgentCallbackManager,
    _aborted,
    _ManagerRail,
    _merge_extras,
    rail as rail_decorator,
)
from .types import AgentCallbackEvent, AgentCard, ToolCallInputs

__all__ = ["AbilityManager", "ReActAgent", "ReActAgentConfig"]

logger = logging.getLogger("openjiuwen_py.single_agent")
_running_agents = contextvars.ContextVar("openjiuwen_py.running_agents", default=())


def _extract_card(item: Any) -> ToolCard:
    if isinstance(item, ToolCard):
        return item
    card = getattr(item, "card", None)
    if isinstance(card, ToolCard):
        return card
    if card is not None:
        return ToolCard.from_wire(card)
    return ToolCard.from_wire(item)


def _file_resource_key(name: str, arguments: str | dict) -> str | None:
    """直调和 Core 派发共用文件资源键，非法参数留给执行阶段报告。"""
    if name not in ("read_file", "write_file", "edit_file"):
        return None
    if isinstance(arguments, str):
        try:
            arguments = json.loads(arguments)
        except (ValueError, RecursionError):
            return None
    path = arguments.get("file_path") if isinstance(arguments, dict) else None
    if not isinstance(path, str) or not path.strip():
        return None
    normalized = os.path.normcase(os.path.abspath(os.path.expanduser(path.strip())))
    return f"file:{normalized}"


def _format_tool_message_content(result: Any) -> str:
    if getattr(result, "success", None) is False and getattr(result, "error", None):
        return str(result.error)
    data = getattr(result, "data", None)
    if isinstance(data, dict) and "content" in data:
        content = str(data["content"] or "")
        if content or getattr(result, "success", None) is not True:
            return content
        path = data.get("path")
        suffix = f" path={path}" if path else ""
        return f"Tool succeeded but returned empty content.{suffix}"
    return str(result)


def _without_auth_headers(headers: dict | None) -> dict | None:
    if not headers:
        return None
    auth_names = ("authorization", "cookie", "token", "api-key", "access-key", "secret", "password")
    return {
        key: value
        for key, value in headers.items()
        if not str(key).lower().replace("_", "-").endswith(auth_names)
    } or None


class ReActAgentConfig(_ExtraConfig):
    """`ReActAgent` 配置类（对齐 `openjiuwen.core.single_agent.agents.react_agent.ReActAgentConfig`）。"""

    _KNOWN = (
        "model_name",
        "model_provider",
        "api_key",
        "api_base",
        "custom_headers",
        "prompt_template_name",
        "prompt_template",
        "prompt_mode",
        "max_iterations",
        "parallel_tool_calls",
        "model_client_config",
        "model_config_obj",
        "sys_operation_id",
        "kv_cache_affinity_config",
        "context_engine_config",
        "context_processors",
        "workspace",
    )

    model_name: str = ""
    model_provider: str = "OpenAI"
    api_key: str = ""
    api_base: str = ""
    custom_headers: dict | None = None
    prompt_template_name: str = ""
    prompt_template: list | None = None
    prompt_mode: str = "full"
    max_iterations: int = 5
    parallel_tool_calls: bool = True
    model_client_config: ModelClientConfig | dict | None = None
    model_config_obj: ModelRequestConfig | dict | None = None
    sys_operation_id: str | None = None
    kv_cache_affinity_config: dict | None = None
    context_engine_config: Any = None
    context_processors: list | None = None
    workspace: Any = None

    def __init__(self, **kwargs: Any) -> None:
        # 与 Model 共用字典归一规则，构造时只生成一次 client_id。
        if isinstance(kwargs.get("model_client_config"), dict):
            kwargs["model_client_config"] = ModelClientConfig.from_wire(kwargs["model_client_config"])
        if isinstance(kwargs.get("model_config_obj"), dict):
            kwargs["model_config_obj"] = ModelRequestConfig.from_wire(kwargs["model_config_obj"])
        if "prompt_template" not in kwargs or kwargs["prompt_template"] is None:
            kwargs["prompt_template"] = []
        if "context_processors" not in kwargs or kwargs["context_processors"] is None:
            kwargs["context_processors"] = []
        super().__init__(**kwargs)
        # Core 依赖顶层路由字段检测客户端切换，实际建连则读取嵌套配置。
        if isinstance(self.model_client_config, ModelClientConfig):
            self._set_model_client(self.model_client_config)
        elif self.model_client_config is None and {"model_provider", "api_key", "api_base"} & kwargs.keys():
            self.configure_model_provider(self.model_provider, self.api_key, self.api_base)
        if self.model_name:
            self.configure_model(self.model_name)
        elif isinstance(self.model_config_obj, ModelRequestConfig):
            self.model_name = self.model_config_obj.model_name
        cache = self.kv_cache_affinity_config
        if cache is not None:
            if not isinstance(cache, dict):
                cache = cache.model_dump()
            self.configure_kv_cache_affinity(**cache)

    def configure_kv_cache_affinity(
        self, *, enable_kv_cache_release: bool = False, enable_kv_cache_affinity: bool = False
    ) -> ReActAgentConfig:
        """为支持该协议的 Python 客户端启用会话亲和。当前绑定不执行缓存窗口释放。"""
        if enable_kv_cache_release and enable_kv_cache_affinity:
            raise ValueError("KV cache release and affinity cannot both be enabled")
        if enable_kv_cache_release:
            raise NotImplementedError("KV cache window release is not supported")
        self.kv_cache_affinity_config = {
            "enable_kv_cache_affinity": enable_kv_cache_affinity,
            "enable_kv_cache_release": False,
        }
        return self

    def _set_model_client(self, client: ModelClientConfig) -> None:
        previous = self.model_client_config
        if previous is not None and previous is not client:
            previous = ModelClientConfig.from_wire(previous)
            # 切换服务或凭据时不向新客户端转发旧认证头。保留非认证头和连接参数。
            if (previous.client_provider, previous.api_key, previous.api_base) != (
                client.client_provider, client.api_key, client.api_base
            ):
                client.custom_headers = _without_auth_headers(client.custom_headers)
                self.custom_headers = _without_auth_headers(self.custom_headers)
        self.model_client_config = client
        self.model_provider = client.client_provider
        self.api_key = client.api_key
        self.api_base = client.api_base

    def configure_model_client(
        self,
        provider: str,
        api_key: str,
        api_base: str,
        model_name: str,
        verify_ssl: bool = True,
        ssl_cert: str | None = None,
        headers: dict | None = None,
    ) -> ReActAgentConfig:
        client = ModelClientConfig(
            client_provider=provider,
            api_key=api_key,
            api_base=api_base,
            verify_ssl=verify_ssl,
            ssl_cert=ssl_cert,
            custom_headers=self.custom_headers,
        )
        self._set_model_client(client)
        if headers:
            client.custom_headers = {**(client.custom_headers or {}), **headers}
        return self.configure_model(model_name)

    def configure_model(self, model_name: str) -> ReActAgentConfig:
        # 可能有其他 Agent 共享传入的模型配置，改名只影响当前配置。
        request = copy(ModelRequestConfig.from_wire(self.model_config_obj))
        request.model_name = model_name
        self.model_config_obj = request
        self.model_name = model_name
        return self

    def configure_model_provider(
        self, provider: str, api_key: str, api_base: str
    ) -> ReActAgentConfig:
        client = copy(ModelClientConfig.from_wire(self.model_client_config))
        if self.model_client_config is None:
            client.custom_headers = self.custom_headers
        client.client_provider = provider
        client.api_key = api_key
        client.api_base = api_base
        self._set_model_client(client)
        return self

    def configure_prompt(self, prompt_name: str) -> ReActAgentConfig:
        self.prompt_template_name = prompt_name
        return self

    def configure_prompt_template(self, prompt_template: list[dict]) -> ReActAgentConfig:
        self.prompt_template = list(prompt_template or [])
        return self

    def configure_max_iterations(self, max_iterations: int) -> ReActAgentConfig:
        self.max_iterations = int(max_iterations)
        return self

    def configure_parallel_tool_calls(self, parallel: bool) -> ReActAgentConfig:
        self.parallel_tool_calls = bool(parallel)
        return self

    def configure_custom_headers(self, headers: dict) -> ReActAgentConfig:
        self.custom_headers = dict(headers)
        if isinstance(self.model_client_config, ModelClientConfig):
            existing = dict(self.model_client_config.custom_headers or {})
            existing.update(self.custom_headers)
            self.model_client_config.custom_headers = existing
        return self

    def configure_context_engine(
        self,
        max_context_message_num: int | None = None,
        default_window_round_num: int | None = None,
        enable_reload: bool = False,
    ) -> ReActAgentConfig:
        self.context_engine_config = {
            "max_context_message_num": max_context_message_num if max_context_message_num is not None else 200,
            "default_window_round_num": default_window_round_num if default_window_round_num is not None else 10,
            "enable_reload": bool(enable_reload),
        }
        return self

    def configure_workspace(self, workspace: Any) -> ReActAgentConfig:
        self.workspace = workspace
        return self

    def to_wire(self) -> dict:
        wire: dict[str, Any] = {
            "model_name": self.model_name or "",
            "model_provider": self.model_provider or "OpenAI",
            "api_key": self.api_key or "",
            "api_base": self.api_base or "",
            "prompt_template_name": self.prompt_template_name or "",
            "prompt_template": jsonable(self.prompt_template or []),
            "prompt_mode": self.prompt_mode or "full",
            "max_iterations": int(self.max_iterations),
            "parallel_tool_calls": bool(self.parallel_tool_calls),
            "context_processors": jsonable(self.context_processors or []),
        }
        if self.custom_headers is not None:
            wire["custom_headers"] = jsonable(self.custom_headers)
        if self.model_client_config is not None:
            wire["model_client_config"] = (
                self.model_client_config.to_wire()
                if hasattr(self.model_client_config, "to_wire")
                else jsonable(self.model_client_config)
            )
        if self.model_config_obj is not None:
            wire["model_config_obj"] = (
                self.model_config_obj.to_wire()
                if hasattr(self.model_config_obj, "to_wire")
                else jsonable(self.model_config_obj)
            )
        if self.sys_operation_id is not None:
            wire["sys_operation_id"] = self.sys_operation_id
        if self.context_engine_config is not None:
            wire["context_engine_config"] = jsonable(self.context_engine_config)
        if self.workspace is not None:
            wire["workspace"] = jsonable(self.workspace)
        return wire


class _ToolDispatchGroup:
    """按回调改写后的实际目标限制本组并发，保留同资源调用的模型顺序。"""

    def __init__(self, declared: list[tuple[str, str | None]]) -> None:
        self._pending = dict(enumerate(declared))
        self._queued: dict[int, asyncio.Task] = {}
        self._stopped = False
        self.skipped: set[int] = set()
        self._waiting: dict[int, tuple[bool, str | None]] = {}
        self._running: dict[int, tuple[bool, str | None]] = {}
        self._changed = asyncio.Event()

    def begin(self, index: int) -> bool:
        if self._stopped:
            return False
        self._queued[index] = asyncio.current_task()
        return True

    def stop(self, index: int) -> None:
        # 已派发的工具继续收尾。尚未结束 before 或等待资源的同组任务不产生工具结果。
        self._stopped = True
        for peer, task in self._queued.items():
            if peer != index and peer not in self.skipped:
                self.skipped.add(peer)
                task.cancel()

    def _blocked(self, index: int, redirected: bool) -> bool:
        parallel, resource = self._waiting[index]
        for earlier, (_, key) in self._pending.items():
            if earlier >= index:
                continue
            # before 可能等待独立资源的 after；后项重定向到新资源时，等前项确认目标。
            if not parallel or (resource is not None and (redirected or key == resource)):
                return True
        for earlier, (shared, key) in self._waiting.items():
            if earlier < index and (not parallel or not shared or (resource is not None and key == resource)):
                return True
        for shared, key in self._running.values():
            if not parallel or not shared or (resource is not None and key == resource):
                return True
        return False

    async def enter(self, index: int, name: str, parallel: bool, resource: str | None) -> None:
        # 同组任务共享一个事件循环，检查与占用之间不让出执行权。
        original = self._pending.pop(index, (name, resource))
        redirected = original != (name, resource)
        self._waiting[index] = (parallel, resource)
        self._changed.set()
        # 先让本轮已被唤醒的前置回调发布实际目标，不等候仍依赖其他工具结果的回调。
        if parallel and any(earlier < index for earlier in self._pending):
            await asyncio.sleep(0)
        while not self._stopped and self._blocked(index, redirected):
            self._changed.clear()
            await self._changed.wait()
        if self._stopped:
            raise asyncio.CancelledError
        self._queued.pop(index, None)
        self._running[index] = self._waiting.pop(index)
        self._changed.set()

    def finish(self, index: int) -> None:
        self._queued.pop(index, None)
        self._pending.pop(index, None)
        self._waiting.pop(index, None)
        self._running.pop(index, None)
        self._changed.set()


class _DirectToolContext(AgentCallbackContext):
    """直调没有 Core 为异常构造消息，回调和调用方应看到同一条可改写的消息。"""

    def __init__(self, call: ToolCall, **kwargs: Any) -> None:
        inputs = ToolCallInputs(tool_call=call, tool_name=call.name or "", tool_args=call.arguments)
        super().__init__(event=AgentCallbackEvent.BEFORE_TOOL_CALL, inputs=inputs, **kwargs)
        self._original_inputs = copy(inputs)
        self._call_id = call.id or ""

    def _error_message(self) -> ToolMessage:
        error = self.exception
        stage = self.extra.get("openjiuwen.tool_stage")
        if stage == "before_tool_abort" or _aborted(error):
            content = f"Ability execution error: {error}"
        elif stage == "runner_started":
            content = f"Runner started event failed before tool dispatch: {error}"
        elif stage == "runner_finished":
            content = f"Runner finished event failed after tool completion: {error}"
        elif stage == "not_found" or getattr(error, "_ojw_invalid_arguments", False):
            content = str(error)
        else:
            content = f"Tool execution error: {error}"
        return ToolMessage(tool_call_id=self._call_id, content=content)

    async def fire(self, event: AgentCallbackEvent) -> None:
        if event == AgentCallbackEvent.BEFORE_TOOL_CALL and self.retry_attempt:
            self.inputs = copy(self._original_inputs)
        elif event == AgentCallbackEvent.ON_TOOL_EXCEPTION:
            self.inputs.tool_msg = self._error_message()
        await super().fire(event)
        if event in (AgentCallbackEvent.ON_TOOL_EXCEPTION, AgentCallbackEvent.AFTER_TOOL_CALL):
            msg = getattr(self.inputs, "tool_msg", None)
            if isinstance(msg, dict):
                msg = ToolMessage.from_wire(msg)
            if isinstance(msg, ToolMessage):
                if msg.tool_call_id != self._call_id:
                    msg = copy(msg)
                    msg.tool_call_id = self._call_id
                self.inputs.tool_msg = msg


class AbilityManager:
    """绑定到单个 `ReActAgent` 的能力管理器（实例级严格隔离，禁用全局回退）。"""

    def __init__(self, rust_agent: RustReActAgent | None = None) -> None:
        self._rust = rust_agent
        self._owner_id = uuid.uuid4().hex
        self._cards: dict[str, ToolCard] = {}
        self._tools: dict[str, Tool] = {}

    @property
    def owner_id(self) -> str:
        return self._owner_id

    @staticmethod
    def qualify_tool_id(card: ToolCard, owner_id: str | None) -> str:
        """返回宿主注册工具时使用的 ID，不修改原卡片。"""
        if card.stateless or not owner_id:
            return card.id or card.name
        return f"{card.name}_{owner_id}"

    def add(self, ability_or_list: Any) -> Any:
        if isinstance(ability_or_list, (list, tuple)):
            return [self.add(item) for item in ability_or_list]
        if hasattr(ability_or_list, "invoke") and hasattr(ability_or_list, "card"):
            return self.add_tool(ability_or_list)
        card = _extract_card(ability_or_list)
        return self.add_ability(card)

    def add_ability(self, card: Any, tool: Any = None) -> bool:
        if tool is None and hasattr(card, "invoke") and hasattr(card, "card"):
            tool = card
            card = tool.card
        resolved_card = card if isinstance(card, ToolCard) else _extract_card(card)
        name = resolved_card.name
        if not name:
            raise ValueError("ToolCard.name must not be empty")
        # Rust 从工具实例取卡片，Python 用传入的卡片做调度和清理。两侧必须一致。
        if tool is not None and resolved_card != _extract_card(tool):
            raise ValueError("card must match tool.card")
        if tool is None and name in self._cards:
            return False
        if self._rust is not None:
            if tool is not None:
                added = self._rust.add_tool(tool)
            else:
                added = self._rust.add_tool_card(resolved_card)
            if not added:
                return False
        self._cards[name] = resolved_card
        if tool is not None:
            self._tools[name] = tool
        return True

    def add_tool(self, tool: Any) -> bool:
        card = getattr(tool, "card", None)
        if card is None:
            raise ValueError("tool must expose a 'card' attribute")
        return self.add_ability(card, tool)

    def remove(self, name: str) -> bool:
        return self.remove_ability(name)

    def remove_ability(self, name: str) -> bool:
        existed = name in self._cards or name in self._tools
        if self._rust is not None:
            rust_removed = self._rust.remove_ability(name)
            existed = existed or rust_removed
        self._cards.pop(name, None)
        self._tools.pop(name, None)
        return existed

    def list(self) -> list[ToolCard]:
        return list(self._cards.values())

    def list_tool_info(self) -> list[dict]:
        return [card.tool_info() for card in self._cards.values()]

    def get_tool(self, name: str) -> Tool | None:
        return self._tools.get(name)

    def teardown_tools(self) -> None:
        """清理归属本实例的全部工具，不影响其他同名工具实例。"""
        for name in list(self._cards.keys()):
            self.remove_ability(name)
        for name in list(self._tools.keys()):
            self.remove_ability(name)

    def _dispatch_policy(self, tool_name: str, arguments: str | dict) -> tuple[bool, str | None]:
        card = self._cards.get(tool_name)
        if card is None:
            return True, None
        key = card.properties.get("resource_key")
        if not isinstance(key, str) or not key.strip():
            key = _file_resource_key(tool_name, arguments)
        return bool(card.parallel_safe), key

    def _tool_timeout(self, tool_name: str) -> float:
        card = self._cards.get(tool_name)
        if card is None:
            return DEFAULT_TOOL_TIMEOUT_S
        return card.resolve_timeout_seconds()

    async def execute(
        self,
        ctx: Any,
        tool_call: ToolCall | Iterable[ToolCall],
        session: Any = None,
        parallel_tool_calls: bool = True,
        tag: str | None = None,
    ) -> list[tuple[Any, ToolMessage]]:
        """对齐 `openjiuwen.core.single_agent.AbilityManager.execute` 的工具执行入口。"""
        calls = [tool_call] if isinstance(tool_call, (ToolCall, dict)) else list(tool_call)
        results = []
        for group in self._groups(calls, parallel_tool_calls):
            if getattr(ctx, "has_force_finish_request", False):
                break
            snapshot = dict(getattr(ctx, "extra", {}) or {})
            children = []
            dispatch = None
            if len(group) > 1:
                dispatch = _ToolDispatchGroup(
                    [(tc.name, self._dispatch_policy(tc.name, tc.arguments)[1]) for tc in group],
                )
            work = [
                self._execute_one(ctx, tc, session, tag, children, dispatch, index)
                for index, tc in enumerate(group)
            ]
            try:
                if len(work) == 1:
                    results.append(await work[0])
                else:
                    tasks = [asyncio.create_task(coro) for coro in work]
                    try:
                        completed = await asyncio.gather(*tasks)
                        results.extend(item for item in completed if item is not None)
                    finally:
                        for task in tasks:
                            if not task.done():
                                task.cancel()
                        await asyncio.gather(*tasks, return_exceptions=True)
            finally:
                if isinstance(getattr(ctx, "extra", None), dict):
                    _merge_extras(ctx.extra, snapshot, [child.extra for child in children])
            for child in children:
                finish = getattr(child, "_consumed_force_finish", None) or child.consume_force_finish()
                if finish is not None:
                    ctx.request_force_finish(finish.result)
                    return results
        return results

    def _groups(self, calls, parallel):
        group = []
        resources = set()
        for call in calls:
            tc = call if isinstance(call, ToolCall) else ToolCall.from_wire(call)
            safe, resource = self._dispatch_policy(tc.name, tc.arguments)
            exclusive = not parallel or not safe
            if group and (exclusive or resource in resources):
                yield group
                group = []
                resources.clear()
            if exclusive:
                yield [tc]
            else:
                group.append(tc)
                if resource:
                    resources.add(resource)
        if group:
            yield group

    async def _execute_one(
        self,
        outer_ctx: Any,
        tc: Any,
        session: Any,
        tag: str | None,
        children: list[AgentCallbackContext],
        dispatch: _ToolDispatchGroup | None,
        index: int,
    ) -> tuple[Any, ToolMessage] | None:
        if dispatch is not None and not dispatch.begin(index):
            return None
        tc_obj = tc if isinstance(tc, ToolCall) else ToolCall.from_wire(tc)
        tc_id = tc_obj.id or ""
        extra_snapshot = dict(getattr(outer_ctx, "extra", {}) or {})
        extra_snapshot.pop("openjiuwen.tool_stage", None)
        extra_snapshot.pop("openjiuwen.tool_dispatched", None)

        # 派发前 Context 构造失败（基础设施错误）：直接向上抛出，绝不吞成 (None, ToolMessage)。
        tool_ctx = _DirectToolContext(
            tc_obj,
            agent=getattr(outer_ctx, "agent", None),
            session=session if session is not None else getattr(outer_ctx, "session", None),
            context=getattr(outer_ctx, "context", None),
            extra=extra_snapshot,
            manager=getattr(outer_ctx, "_manager", None),
        )

        children.append(tool_ctx)
        try:
            result = await self._run_railed_tool(tool_ctx, tc_obj, tag, dispatch, index)
            finish = getattr(tool_ctx, "_consumed_force_finish", None)
            if finish is not None:
                result = (finish.result, ToolMessage(tool_call_id=tc_id, content=str(finish.result)))
            # after 钩子可分别改写原始返回值和面向模型的消息。
            inputs = tool_ctx.inputs
            if isinstance(inputs, ToolCallInputs):
                return (
                    inputs.tool_result if inputs.tool_result is not None else result[0],
                    inputs.tool_msg if inputs.tool_msg is not None else result[1],
                )
            return result
        except asyncio.CancelledError:
            if dispatch is not None:
                if index in dispatch.skipped:
                    return None
                dispatch.stop(index)
            raise
        except Exception as exc:
            # 区分基础设施/结果转换失败 vs 业务拒绝/工具异常：
            stage = getattr(exc, "_ojw_tool_stage", None)
            if tool_ctx.exception is not exc or stage in {"infra", "result_conversion"}:
                if dispatch is not None:
                    dispatch.stop(index)
                raise
            return tool_ctx.inputs.tool_result, tool_ctx.inputs.tool_msg or tool_ctx._error_message()
        finally:
            # 回调拒绝、短路、参数异常时工具体不会执行，也必须释放待派发位置。
            if dispatch is not None:
                if tool_ctx.has_force_finish_request or getattr(tool_ctx, "_consumed_force_finish", None):
                    dispatch.stop(index)
                dispatch.finish(index)

    @rail_decorator(
        before=AgentCallbackEvent.BEFORE_TOOL_CALL,
        after=AgentCallbackEvent.AFTER_TOOL_CALL,
        on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION,
    )
    async def _run_railed_tool(
        self,
        tool_ctx: AgentCallbackContext,
        tc: ToolCall,
        tag: str | None,
        dispatch: _ToolDispatchGroup | None,
        index: int,
    ) -> tuple[Any, ToolMessage]:
        del tag
        tc_id = tc.id or ""
        inputs_obj = tool_ctx.inputs
        effective_tc = getattr(inputs_obj, "tool_call", None) or tc
        tool_name = getattr(inputs_obj, "tool_name", None) or effective_tc.name or ""

        # BeforeToolCall rail 快捷结果：直接跳过工具执行。
        preset_result = getattr(inputs_obj, "tool_result", None)
        if preset_result is not None:
            preset_msg = getattr(inputs_obj, "tool_msg", None)
            if not isinstance(preset_msg, ToolMessage):
                preset_msg = ToolMessage(
                    tool_call_id=tc_id,
                    content=_format_tool_message_content(preset_result),
                )
            inputs_obj.tool_msg = preset_msg
            return (preset_result, preset_msg)

        # 解析并校验工具参数（派发前失败恒标 dispatched=False）。
        raw_args = getattr(inputs_obj, "tool_args", None)
        if raw_args is None:
            raw_args = getattr(effective_tc, "arguments", "{}")
        try:
            payload = json.loads(raw_args) if isinstance(raw_args, str) else raw_args
            if not isinstance(payload, dict):
                raise ValueError("Tool arguments must be a JSON object")
        except ValueError as exc:
            err = ValueError(f"Invalid tool arguments JSON: {exc}. Raw arguments: {raw_args!r}")
            err._ojw_dispatched = False
            err._ojw_tool_stage = "validation"
            err._ojw_invalid_arguments = True
            raise err from exc

        # 严格按当前 AbilityManager 实例查找，禁止回退全局 Runner.resource_mgr。
        tool = self._tools.get(tool_name)
        if tool is None:
            err = LookupError(f"Ability not found in resource_mgr: {tool_name}")
            err._ojw_dispatched = False  # type: ignore[attr-defined]
            err._ojw_tool_stage = "not_found"  # type: ignore[attr-defined]
            raise err

        timeout_s = self._tool_timeout(tool_name)
        if dispatch is not None:
            await dispatch.enter(index, tool_name, *self._dispatch_policy(tool_name, payload))
        try:
            coro = _managed_invoke(tool.invoke)(payload, tool_ctx.session)
            result = await asyncio.wait_for(coro, timeout=timeout_s)
        except asyncio.TimeoutError as exc:
            if getattr(exc, "_ojw_tool_stage", None) in {"runner_started", "runner_finished"}:
                raise
            err = TimeoutError(f"Tool '{tool_name}' timed out after {timeout_s}s")
            err._ojw_dispatched = True  # type: ignore[attr-defined]
            err._ojw_tool_stage = "execution"  # type: ignore[attr-defined]
            raise err from exc
        finally:
            if dispatch is not None:
                dispatch.finish(index)

        inputs_obj.tool_result = result
        tool_ctx.extra["openjiuwen.tool_dispatched"] = True
        try:
            tool_msg = ToolMessage(tool_call_id=tc_id, content=_format_tool_message_content(result))
        except Exception as exc:
            exc._ojw_tool_stage = "result_conversion"
            exc._ojw_dispatched = True
            raise
        inputs_obj.tool_msg = tool_msg
        return (result, tool_msg)


class _PromptBuilderFacade:
    """`ReActAgent.prompt_builder` 轻量视图，直连底层 Rust `SystemPromptBuilder`。"""

    def __init__(self, agent: ReActAgent) -> None:
        self._agent = agent

    def add_section(self, name: str, content: Any = None, priority: int = 50) -> _PromptBuilderFacade:
        self._agent.add_prompt_builder_section(name, content, priority=priority)
        return self

    def remove_section(self, name: str) -> bool:
        removed = self._agent._rust.remove_prompt_builder_section(name)
        self._agent._prompt_sections.pop(name, None)
        return removed

    def has_section(self, name: str) -> bool:
        return bool(self._agent._rust.prompt_builder_has_section(name))

    def get_section(self, name: str) -> Any:
        return self._agent._prompt_sections.get(name)

    def build(self) -> str:
        return str(self._agent._rust.prompt_builder_build())


class _AgentContextEngine:
    """访问本 Agent 已加载的默认上下文，使用和推理相同的私有会话 ID。"""

    def __init__(self, rust: RustReActAgent) -> None:
        self._rust = rust

    def get_context(self, context_id="default_context_id", session_id=None):
        from ..context import ModelContext

        if not session_id or context_id not in (None, "default_context_id"):
            return None
        context = self._rust.session_context(session_id)
        return ModelContext(context) if context is not None else None

    async def save_contexts(self, session, context_ids=None) -> None:
        if context_ids is None or "default_context_id" in context_ids:
            await self._rust.save_session_context_async(session)

    async def clear_context(self, context_id=None, session_id=None) -> None:
        if not session_id:
            raise ValueError("session_id is required to clear an agent context")
        if context_id in (None, "default_context_id"):
            self._rust.clear_session_context(session_id)


class ReActAgent:
    """常驻有状态 `ReActAgent`（对齐 `openjiuwen.core.single_agent.agents.react_agent.ReActAgent`）。"""

    def __init__(
        self,
        card: AgentCard | dict,
        config: ReActAgentConfig | dict | None = None,
    ) -> None:
        self._card = card if isinstance(card, AgentCard) else AgentCard.from_wire(card)
        if config is None:
            self._config = ReActAgentConfig()
        elif isinstance(config, ReActAgentConfig):
            self._config = config
        else:
            self._config = ReActAgentConfig(**dict(config))
        self._rust = RustReActAgent(self._card.to_wire(), self._config.to_wire(), managed_dispatch=True)
        self._rust.register_rail(_ManagerRail())
        self._ability_manager = AbilityManager(self._rust)
        self._callback_manager = AgentCallbackManager(self._card.id)
        self._registered_rails: list[tuple[Any, list[ToolCard]]] = []
        self._prompt_sections: dict[str, tuple[Any, int]] = {}
        self._prompt_builder = _PromptBuilderFacade(self)
        self.context_engine = _AgentContextEngine(self._rust)
        self._llm: Any = None
        self._closed = False

    @property
    def card(self) -> AgentCard:
        return self._card

    @property
    def agent_id(self) -> str:
        return self._card.id

    @property
    def config(self) -> ReActAgentConfig:
        return self._config

    @property
    def ability_manager(self) -> AbilityManager:
        return self._ability_manager

    @property
    def agent_callback_manager(self) -> AgentCallbackManager:
        return self._callback_manager

    @property
    def prompt_builder(self) -> _PromptBuilderFacade:
        return self._prompt_builder

    system_prompt_builder = prompt_builder

    @property
    def react_agent(self) -> ReActAgent:
        return self

    def configure(self, config: ReActAgentConfig | dict) -> ReActAgent:
        updated = config if isinstance(config, ReActAgentConfig) else ReActAgentConfig(**dict(config))
        self._rust.configure(updated.to_wire())
        self._config = updated
        # 重放通过 add_prompt_builder_section 显式添加的 section
        for sec_name, (sec_content, sec_priority) in self._prompt_sections.items():
            self._rust.add_prompt_builder_section(sec_name, sec_content, sec_priority)
        return self

    def get_config(self) -> ReActAgentConfig:
        return self._config

    def set_llm(self, model: Any) -> ReActAgent:
        self._rust.set_llm(model)
        self._llm = model
        return self

    def add_prompt_builder_section(
        self,
        name: str,
        content: Any = None,
        priority: int = 50,
    ) -> ReActAgent:
        """添加/更新或移除（`content=None`）系统提示词 section。

        对齐 `openjiuwen.core` 及 `skill_rail.py:110`：传入 `content=None` 时移除指定 section。
        """
        self._rust.add_prompt_builder_section(name, content, int(priority))
        if content is None:
            self._prompt_sections.pop(name, None)
        else:
            self._prompt_sections[name] = (content, int(priority))
        return self

    def register_skill(self, skill_path: str | list[str]) -> ReActAgent:
        self._rust.register_skill(skill_path)
        return self

    async def register_rail(self, rail: Any) -> ReActAgent:
        """注册 rail：依次执行 `rail.init(self)`、注册 `rail.tools`、登记 Python/Rust 回调。

        若中途任一步骤失败，自动回滚 `rail.uninit(self)` 与已注册状态。
        """
        if self._closed:
            raise RuntimeError("ReActAgent is closed")
        init_started = False
        registered_tools: list[ToolCard] = []
        try:
            init = getattr(rail, "init", None)
            if callable(init):
                # init 可能在注册部分工具后失败，仍需调用 uninit 释放已获得的资源。
                init_started = True
                res = init(self)
                if inspect.isawaitable(res):
                    await res

            rail_tools = getattr(rail, "tools", None)
            if rail_tools:
                for item in rail_tools:
                    card = _extract_card(item)
                    if card.name not in self._ability_manager._cards:
                        self._ability_manager.add(item)
                        registered_tools.append(self._ability_manager._cards[card.name])

            # init 已由 ReActAgent.register_rail 单点执行，传 init_agent=False。
            await self._callback_manager.register_rail(rail, agent=self, init_agent=False)
            self._registered_rails.append((rail, registered_tools))
            return self
        except BaseException:
            for card in reversed(registered_tools):
                try:
                    self._ability_manager.remove_ability(card.name)
                except Exception:
                    pass
            if init_started:
                uninit = getattr(rail, "uninit", None)
                if callable(uninit):
                    try:
                        res = uninit(self)
                        if inspect.isawaitable(res):
                            await res
                    except Exception:
                        logger.exception("failed to roll back rail initialization")
            raise

    async def unregister_rail(self, rail: Any) -> None:
        """按身份注销 rail，并调用 `rail.uninit(self)` 清理其注册的资源。"""
        owned = [cards for registered, cards in self._registered_rails if registered is rail]
        if not owned:
            return
        for cards in owned:
            for card in cards:
                if self._ability_manager._cards.get(card.name) is card:
                    self._ability_manager.remove_ability(card.name)
        await self._callback_manager.unregister_rail(rail)

        uninit = getattr(rail, "uninit", None)
        if callable(uninit):
            res = uninit(self)
            if inspect.isawaitable(res):
                await res
        # 仅在清理完成后删除记录，便于宿主重试失败的 uninit。
        self._registered_rails = [entry for entry in self._registered_rails if entry[0] is not rail]

    async def close(self) -> None:
        """释放所有 rail 和工具，报告首个清理错误，允许再次调用以重试。"""
        self._closed = True
        first_error = None
        for rail, _ in list(reversed(self._registered_rails)):
            try:
                await self.unregister_rail(rail)
            except Exception as exc:
                if first_error is None:
                    first_error = exc
                else:
                    logger.exception("failed to unregister rail during ReActAgent.close()")
        self._ability_manager.teardown_tools()
        if first_error is not None:
            raise first_error

    async def invoke(self, inputs: Any, session: Any = None, **kwargs: Any) -> Any:
        """执行一轮 ReActAgent 推理与工具调用（原生协程，支持取消与跨事件循环）。"""
        token = self._enter_run()
        try:
            return await self._rust.invoke_async(
                inputs, session=session, py_agent=self, py_session=session,
                streaming=bool(kwargs.get("_streaming", False)),
            )
        finally:
            _running_agents.reset(token)

    def _enter_run(self):
        if self._closed:
            raise RuntimeError("ReActAgent is closed")
        agents = _running_agents.get()
        if id(self) in agents:
            raise RuntimeError("ReActAgent cannot invoke itself from a callback")
        return _running_agents.set((*agents, id(self)))

    async def stream(
        self, inputs: Any, session: Any = None, stream_modes: Iterable[StreamMode | str] | None = None
    ) -> AsyncIterator[OutputSchema]:
        """流式执行 ReActAgent（异步生成器，支持取消与提前退出清理）。"""
        if isinstance(stream_modes, str):
            stream_modes = [stream_modes]
        modes = None if stream_modes is None else {StreamMode(getattr(m, "mode", m)) for m in stream_modes}
        rust_stream = self._rust.stream_async(
            inputs,
            session=session,
            py_agent=self,
            py_session=session,
        )
        try:
            while True:
                token = self._enter_run()
                try:
                    chunk = await anext(rust_stream)
                except StopAsyncIteration:
                    break
                finally:
                    _running_agents.reset(token)
                frame = OutputSchema(**chunk)
                mode = frame.type if frame.type in (StreamMode.CUSTOM, StreamMode.TRACE) else StreamMode.OUTPUT
                if modes is None or mode in modes:
                    yield frame
        finally:
            await rust_stream.aclose()

    def __repr__(self) -> str:
        return f"ReActAgent(id={self._card.id!r}, name={self._card.name!r})"
