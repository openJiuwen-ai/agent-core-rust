# before_model_call：跳过模型调用

`before_model_call` 在每次模型调用之前触发。它有两种用法：**改写请求**（改 `messages` / `tools`），或**跳过这次模型调用并注入回复**。

## 能做什么

| 动作 | 写法 | 结果 |
| --- | --- | --- |
| 跳过模型、注入回复 | 写 `inputs.response` | 不调用 LLM，该响应作为本轮回复 |
| 改写请求 | 改 `inputs.messages` / `inputs.tools` | 模型按新入参调用 |
| 整轮终止 | `ctx.request_force_finish(result)` | 结束整次 invoke |

载荷是 `ModelCallInputs`：

```rust
pub struct ModelCallInputs {
    pub messages: Vec<serde_json::Value>,
    pub tools: Option<Vec<serde_json::Value>>,
    pub model_context: Option<serde_json::Value>,
    pub response: Option<serde_json::Value>,
}
```

## 跳过模型：注入回复

写 `response` 后框架直接返回，**不会调用 LLM**。关键点在于注入的回复里有没有 `tool_calls`：

| 注入的回复 | 后续 |
| --- | --- |
| 纯文本（无 `tool_calls`） | 本轮即收尾，工具不执行 |
| 带 `tool_calls` | 工具照常执行，然后进入下一轮 |

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use openjiuwen_core::models::AssistantMessage;

struct InjectReplyRail;

#[async_trait]
impl AgentRail for InjectReplyRail {
    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        // 无条件的例子，实际业务里应带上条件判断。
        let Some(mut inputs) = model_inputs(ctx) else { return };
        inputs.response =
            serde_json::to_value(AssistantMessage::new("[rail 伪造回复]")).ok();
        ctx.inputs = serde_json::to_value(&inputs).unwrap();
    }
}
```

`model_inputs(ctx)` / `write_model_inputs(ctx, f)` 是 `jiuwen_callback_demos` 提供的辅助函数：把 `ctx.inputs` 反序列化成 `ModelCallInputs`，改完再写回。自己写等价于：

```rust
fn write_model_inputs(
    ctx: &mut AgentCallbackContext<'_>,
    f: impl FnOnce(&mut ModelCallInputs),
) {
    let Ok(mut inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) else {
        return;
    };
    f(&mut inputs);
    ctx.inputs = serde_json::to_value(&inputs).unwrap();
}
```

注入的响应会被补全两处，避免下游配对失败：

- `role` 为空时补成 `assistant`；
- `tool_calls` 里空的 `id` 补成 `rail_call_<uuid>`。

若不补 `id`，下一轮 assistant 消息里的 tool_call 与工具结果就配不上，provider 会按「未应答的 tool_call」拒绝整次请求（HTTP 400）。

注入的 `response` 无法反序列化为 `AssistantMessage` 时返回错误，而不是静默忽略——静默忽略会让框架以为 rail 没交答案，转而真实调用模型。

## 改写请求

只改入参时，模型照常调用，只是看到的内容不同：

```rust
write_model_inputs(ctx, |inputs| {
    for message in inputs.messages.iter_mut() {
        if message.get("role").and_then(|r| r.as_str()) == Some("user") {
            message["content"] = json!("上海天气怎么样？");
        }
    }
});
```

改写是持久的：同一轮里的第二次模型调用也会看到改写后的消息。

## 与 force_finish 的区别

这是最容易混的一点。

| | 写 `inputs.response` | `request_force_finish` |
| --- | --- | --- |
| 模型调用 | 跳过 | 跳过 |
| 工具执行 | 注入带 `tool_calls` 时**照常执行** | 不执行 |
| 下一轮 | 有 | 没有 |
| 整次 invoke | 继续 | 立即结束 |

需要「这次模型不用调，但流程继续」时写 `response`；需要「整轮到此为止」时 `force_finish`。两者同时出现时 `force_finish` 优先。

## 其他边界

**一、跳过时仍会触发 `after_model_call`。** 所以 rail 可以在这两个钩子上分工：一个负责注入，另一个统一做脱敏或校验。

**二、跳过轮不推进上下文、不做请求预算压缩。** 如果 rail 无条件短路，「上下文」会停在原地，模型每轮都看到同一份消息。无条件短路通常意味着设计有问题。

**三、`after_model_call` 里可以区分「模型真跑了」还是「被跳过」。** 短路时会写 `ctx.extra["llm.skipped_by_rail"] = true`；该标记在真实调用前会被清掉，不会跨轮残留。

## 验证结果

对应 `demo_02_before_model`：

| 场景 | 钩子行为 | 模型调用 | 工具执行 | 最终输出 |
| --- | --- | --- | --- | --- |
| A | 注入纯文本 response | 0 | 0 | `[rail 伪造回复]` |
| B | `force_finish` | 0 | 0 | `[rail 强制结束]` |
| C | 只改 messages | 2 | 1 | 模型答案（工具参数来自改写后的消息） |

```bash
cargo run --release --bin demo_02_before_model
```

[返回 Rail 指南](Readme.md)
