# 消息类型

[模块总览](../model.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/model/types.py`。

| 类型 | 主要字段 | wire 要点 |
| --- | --- | --- |
| `UserMessage` | `role="user"`、`content`、`name`、`metadata` | 扁平 dict |
| `SystemMessage` | `role="system"`、`content`、`name`、`metadata` | 扁平 dict |
| `ToolMessage` | `role="tool"`、`content`、`tool_call_id`、`name`、`metadata` | `tool_call_id` **必填**（core 无 default） |
| `AssistantMessage` | `content`、`tool_calls`、`usage_metadata`、`finish_reason="null"`、`parser_content`、`reasoning_content`、`prompt_token_ids`、`completion_token_ids`、`logprobs` | 保留 `reasoning_content` / `parser_content` |
| `AssistantMessageChunk` | 同 `AssistantMessage` | `content` 必须是 `str` 或 `None`（core 是 `Option<String>`），否则 `to_wire()` 抛 `ValueError` |
| `ToolCall` | `id`、`type="function"`、`name`、`arguments`、`index`、`response_item_id` | `arguments` 为 JSON 字符串。绑定通过消息 metadata 保留 `response_item_id`。自定义模型、模型回调和 Context 均可读取原 ID。ReAct 按 `index` 汇合多个分片的 ID，并将其带入下一轮模型请求。 |
| `UsageMetadata` | token / cost / 延迟字段 | 仅 core 字段进 wire，`reasoning_tokens` / `*_cost` 为 Python-only |

**`finish_reason`**：Python 属性默认值保持 openjiuwen 的字面量 `"null"`（parity），但 `to_wire()` 在值为 `None` / `""` / `"null"` 时**不写入 wire**——core `chunk.rs::add` 采用「后者胜」，字面量 `"null"` 会覆盖真实 `stop` / `tool_calls`；`from_wire()` 缺省时仍还原为 `"null"`。

**通用方法**：每个类型提供 `to_wire()`（core serde 形状，跨 FFI 优先使用）、`from_wire(data)`、`model_dump()` / `to_dict()`（Python 形状）。

**Rust 侧转换**：`py_to_value` 依次尝试 `to_wire` → `model_dump` → `to_dict` → `dict`，再回退 dataclass / Enum / `__dict__`。

构造 `AssistantMessage` 或 `AssistantMessageChunk` 时，`tool_calls` 中的字典会归一为 `ToolCall`。`arguments` 也可以传字典，跨 FFI 时会编码为 JSON 字符串。自定义模型在同一分片中给出多次调用且全部省略 `index` 时，绑定层按列表顺序聚合。跨分片的增量调用应显式提供 `index`。
