"""`openjiuwen.core.foundation.llm` model bindings and request helpers."""

from __future__ import annotations

import json
import re
import uuid

from .kv_cache import KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV, KV_CACHE_AFFINITY_SESSION_ID_ENV
from .types import (
    AssistantMessage,
    AssistantMessageChunk,
    KVCacheExtensionConfig,
    LLMApiMode,
    LLMAuthMode,
    LLMExtensionsConfig,
    ProviderType,
    ResponsesExtensionConfig,
    ModelClientConfig,
    ModelRequestConfig,
    ModelStreamEvent,
    ModelStreamEventKind,
    ReferenceStreamContract,
    SystemMessage,
    ToolCall,
    ToolMessage,
    UsageMetadata,
    UserMessage,
)
from .base import (
    BaseModelClient,
    Model,
    RustModel,
    build_sync_model,
    clear_model_clients,
    list_model_clients,
    register_model_client,
    resolve_model_client,
    unregister_model_client,
)
from .._rust import (
    OpenAIModelClient,
    is_openai_account_provider,
    load_settings_json,
    normalize_provider,
    save_settings_json,
)

__all__ = [
    "KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV",
    "KV_CACHE_AFFINITY_SESSION_ID_ENV",
    "AssistantMessage",
    "BaseModelClient",
    "AssistantMessageChunk",
    "Model",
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
    "OpenAIModelClient",
    "SystemMessage",
    "ToolCall",
    "ToolMessage",
    "UsageMetadata",
    "UserMessage",
    "RustModel",
    "build_headers",
    "clear_model_clients",
    "build_request_body",
    "convert_messages",
    "convert_tools",
    "create_model_client",
    "format_provider_exception",
    "init_model",
    "is_openai_account_provider",
    "iter_sse_events",
    "list_model_clients",
    "load_settings_json",
    "message_from_stream_chunk",
    "normalize_model_client_config",
    "normalize_provider",
    "parse_response",
    "parse_sse_block",
    "register_model_client",
    "raise_for_http_error",
    "resolve_model_client",
    "save_settings_json",
    "summarize_provider_error_text",
    "unregister_model_client",
]

_MAX_ERROR_CHARS = 500


def _as_dict(value) -> dict:
    if isinstance(value, dict):
        return dict(value)
    if value is None:
        return {}
    return dict(getattr(value, "__dict__", {}))


def normalize_model_client_config(config) -> dict:
    """Return a normalized client config with provider and defaults filled."""
    data = _as_dict(config)
    provider = data.get("client_provider") or data.get("provider") or ""
    data["client_provider"] = normalize_provider(str(provider))
    data.setdefault("timeout", ModelClientConfig.timeout)
    data.setdefault("max_retries", ModelClientConfig.max_retries)
    data.setdefault("stream_first_chunk_timeout", ModelClientConfig.stream_first_chunk_timeout)
    data.setdefault("stream_idle_timeout", ModelClientConfig.stream_idle_timeout)
    data.setdefault("use_shared_llm_http_client", ModelClientConfig.use_shared_llm_http_client)
    data.setdefault("verify_ssl", True)
    return data


def summarize_provider_error_text(text) -> str:
    """Return a user-facing error body with HTML/XML pages summarized."""
    cleaned = re.sub(r"<[^>]+>", " ", str(text or ""))
    cleaned = re.sub(r"\s+", " ", cleaned).strip()
    return cleaned[:_MAX_ERROR_CHARS]


def format_provider_exception(exc) -> str:
    """Format a provider exception without flooding HTML/XML bodies."""
    status = getattr(exc, "status_code", None) or getattr(exc, "status", None)
    body = getattr(exc, "body", None)
    text = str(exc) or exc.__class__.__name__
    if body is not None:
        text = f"{text}: {summarize_provider_error_text(body)}"
    else:
        text = summarize_provider_error_text(text)
    return f"[{status}] {text}" if status is not None else text


def build_headers(
    *,
    access_token: str,
    session_id: str | None = None,
    extra_headers: dict[str, str] | None = None,
) -> dict[str, str]:
    """Create HTTP headers for an account-backed Responses request."""
    if not access_token:
        raise ValueError("OpenAI account Responses request requires an access token.")
    headers = {
        str(key): str(value)
        for key, value in (extra_headers or {}).items()
        if str(key).lower() not in {"authorization", "content-type", "accept"}
    }
    headers["Authorization"] = f"Bearer {access_token}"
    headers["Accept"] = "application/json"
    headers["Content-Type"] = "application/json"
    if session_id:
        headers["session_id"] = session_id
        headers["x-client-request-id"] = session_id
    return headers


def _content_text(content) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        parts = []
        for item in content:
            if isinstance(item, dict):
                parts.append(str(item.get("text") or item.get("content") or ""))
            else:
                parts.append(str(item))
        return "".join(parts)
    if content is None:
        return ""
    return str(content)


def convert_messages(messages) -> tuple[str, list[dict]]:
    """Map messages to Responses ``instructions`` and ``input``."""
    if isinstance(messages, str):
        messages = [{"role": "user", "content": messages}]
    instructions: list[str] = []
    inputs: list[dict] = []
    for raw in messages or []:
        message = _as_dict(raw)
        role = str(message.get("role") or "user")
        text = _content_text(message.get("content"))
        if role in {"system", "developer"}:
            if text:
                instructions.append(text)
            continue
        if role == "tool":
            tool_call_id = message.get("tool_call_id") or message.get("id") or ""
            inputs.append(
                {
                    "type": "function_call_output",
                    "call_id": tool_call_id,
                    "output": text,
                }
            )
            continue
        if role == "assistant":
            if text:
                inputs.append(
                    {
                        "role": "assistant",
                        "content": [{"type": "output_text", "text": text}],
                    }
                )
            for tool_call in message.get("tool_calls") or []:
                call = _as_dict(tool_call)
                function = _as_dict(call.get("function"))
                inputs.append(
                    {
                        "type": "function_call",
                        "name": function.get("name") or call.get("name") or "",
                        "arguments": function.get("arguments") or call.get("arguments") or "{}",
                        "call_id": call.get("id") or call.get("call_id") or f"call_{uuid.uuid4().hex}",
                    }
                )
            continue
        inputs.append({"role": "user", "content": [{"type": "input_text", "text": text}]})
    return "\n\n".join(instructions), inputs


def convert_tools(tools) -> list[dict]:
    """Map tool declarations to the Responses ``tools`` shape."""
    converted: list[dict] = []
    for raw in tools or []:
        tool = _as_dict(raw)
        name = tool.get("name") or tool.get("tool_name") or ""
        if not name:
            continue
        parameters = tool.get("parameters") or tool.get("input_params") or {}
        converted.append(
            {
                "type": "function",
                "name": str(name),
                "description": str(tool.get("description") or ""),
                "parameters": parameters if isinstance(parameters, dict) else {},
            }
        )
    return converted


def build_request_body(
    *,
    model: str,
    messages,
    tools=None,
    temperature=None,
    top_p=None,
    max_tokens=None,
    stop=None,
    reasoning=None,
    include_reasoning_encrypted_content: bool = True,
    tool_choice="auto",
    parallel_tool_calls: bool = True,
    store: bool = False,
    extra_body=None,
) -> dict:
    """Create a Responses API request body."""
    if not model:
        raise ValueError("OpenAI account Responses request requires a model.")
    instructions, input_items = convert_messages(messages)
    body = {"model": model, "instructions": instructions, "input": input_items, "store": store}
    for key, value in {
        "temperature": temperature,
        "top_p": top_p,
        "max_output_tokens": max_tokens,
        "stop": stop,
        "reasoning": reasoning,
    }.items():
        if value is not None:
            body[key] = value
    response_tools = convert_tools(tools)
    if response_tools:
        body["tools"] = response_tools
        body["parallel_tool_calls"] = parallel_tool_calls
        if tool_choice is not None:
            body["tool_choice"] = tool_choice
    if include_reasoning_encrypted_content:
        body["include"] = ["reasoning.encrypted_content"]
    if extra_body:
        pending = _as_dict(extra_body)
        nested = pending.pop("extra_body", None)
        if isinstance(nested, dict):
            body.update(nested)
        body.update(pending)
    return body


def parse_sse_block(block) -> dict:
    """Parse one SSE block into ``{event, data, id, retry}``."""
    if isinstance(block, bytes):
        block = block.decode("utf-8", errors="replace")
    event = None
    data_lines: list[str] = []
    identifier = None
    retry = None
    for line in str(block or "").splitlines():
        if not line or line.startswith(":"):
            continue
        field, _, value = line.partition(":")
        value = value[1:] if value.startswith(" ") else value
        if field == "event":
            event = value
        elif field == "data":
            data_lines.append(value)
        elif field == "id":
            identifier = value
        elif field == "retry":
            retry = value
    return {"event": event, "data": "\n".join(data_lines), "id": identifier, "retry": retry}


def iter_sse_events(text):
    """Yield parsed SSE events from a raw stream body."""
    if isinstance(text, bytes):
        text = text.decode("utf-8", errors="replace")
    for block in re.split(r"\r?\n\r?\n", str(text or "")):
        if not block.strip():
            continue
        parsed = parse_sse_block(block)
        data = parsed["data"]
        try:
            parsed["data"] = json.loads(data) if data else None
        except Exception:
            parsed["data"] = data
        yield parsed


def message_from_stream_chunk(chunk) -> dict:
    """Build an assistant message chunk from a Responses stream event."""
    event = _as_dict(chunk)
    delta = event.get("delta")
    if isinstance(delta, dict):
        text = _content_text(delta.get("text") or delta.get("content"))
    else:
        text = _content_text(delta)
    return {"role": "assistant", "content": text}


def parse_response(payload, *, model_name: str = "") -> dict:
    """Turn a complete Responses payload into an assistant message dict."""
    data = _as_dict(payload)
    texts: list[str] = []
    tool_calls: list[dict] = []
    for item in data.get("output") or []:
        item = _as_dict(item)
        if item.get("type") == "message":
            for part in item.get("content") or []:
                part = _as_dict(part)
                if part.get("type") in {"output_text", "text"}:
                    texts.append(str(part.get("text") or ""))
        elif item.get("type") == "function_call":
            tool_calls.append(
                {
                    "id": item.get("call_id") or item.get("id") or "",
                    "type": "function",
                    "function": {
                        "name": item.get("name") or "",
                        "arguments": item.get("arguments") or "{}",
                    },
                }
            )
    return {
        "role": "assistant",
        "content": "".join(texts),
        "tool_calls": tool_calls,
        "model": model_name or data.get("model") or "",
    }


def raise_for_http_error(status_code: int, body="") -> None:
    """Raise for a non-2xx Responses HTTP status."""
    if int(status_code) >= 400:
        raise RuntimeError(f"HTTP {status_code}: {summarize_provider_error_text(body)}")


def init_model(client_config_json: str, model_config_json: str | None = None) -> RustModel:
    """Build a synchronous `RustModel` from JSON config documents (compat entry).

    保持旧绑定行为：返回底层同步句柄（`invoke(model_name, messages_json)`），配置
    先过 `from_wire` 归一（缺 `client_id` 也能用）。需要 openjiuwen 语义的异步门面
    请用 `Model(...)`。
    """
    return build_sync_model(client_config_json, model_config_json)


def create_model_client(client_config_json: str, model_config_json: str | None = None) -> RustModel:
    """Alias of `init_model` kept for openjiuwen parity（同样返回同步句柄）。"""
    return build_sync_model(client_config_json, model_config_json)
