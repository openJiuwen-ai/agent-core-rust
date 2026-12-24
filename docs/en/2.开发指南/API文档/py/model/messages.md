# Message types

[Module overview](../model.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/model/types.py`.

| Type | Main fields | Wire notes |
| --- | --- | --- |
| `UserMessage` | `role="user"`, `content`, `name`, `metadata` | flat dict |
| `SystemMessage` | `role="system"`, `content`, `name`, `metadata` | flat dict |
| `ToolMessage` | `role="tool"`, `content`, `tool_call_id`, `name`, `metadata` | `tool_call_id` is **required** (core has no default) |
| `AssistantMessage` | `content`, `tool_calls`, `usage_metadata`, `finish_reason="null"`, `parser_content`, `reasoning_content`, `prompt_token_ids`, `completion_token_ids`, `logprobs` | keeps `reasoning_content` / `parser_content` |
| `AssistantMessageChunk` | same as `AssistantMessage` | `content` must be `str` or `None` (core is `Option<String>`); otherwise `to_wire()` raises `ValueError` |
| `ToolCall` | `id`, `type="function"`, `name`, `arguments`, `index`, `response_item_id` | `arguments` is a JSON string. Message metadata preserves `response_item_id` across custom models, model hooks and Context operations. ReAct combines IDs from separate chunks by `index` and carries them into the next model request. |
| `UsageMetadata` | token / cost / latency fields | only core fields cross the wire; `reasoning_tokens` / `*_cost` are Python-only |

**`finish_reason`**: the Python attribute keeps openjiuwen's literal `"null"` default (parity), but `to_wire()` **omits it** when the value is `None` / `""` / `"null"` — core `chunk.rs::add` lets the latter chunk win, so a literal `"null"` would overwrite a real `stop` / `tool_calls`; `from_wire()` still restores `"null"` when the key is absent.

**Common methods**: every type provides `to_wire()` (core serde shape, preferred across the FFI), `from_wire(data)` and `model_dump()` / `to_dict()` (Python shape).

**Rust-side conversion**: `py_to_value` tries `to_wire` → `model_dump` → `to_dict` → `dict`, then falls back to dataclass / Enum / `__dict__`.

The `AssistantMessage` and `AssistantMessageChunk` constructors convert dictionaries in `tool_calls` to `ToolCall` objects. A dictionary passed as `arguments` is encoded as JSON at the FFI boundary. For multiple calls in one custom model chunk with all indices omitted, aggregation follows list order. Supply explicit indices for deltas spanning multiple chunks.
