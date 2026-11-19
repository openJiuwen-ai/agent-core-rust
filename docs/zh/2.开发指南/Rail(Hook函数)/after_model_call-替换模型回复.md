# after_model_call：替换模型回复

`after_model_call` 在模型返回之后、工具执行之前触发，改写的是完整的模型回复。

## 能做什么

| 动作 | 写法 | 结果 |
| --- | --- | --- |
| 替换回复正文 | 改 `inputs.response.content` | 最终答复变成新内容 |
| 删掉工具调用 | 把 `response` 换成纯文本消息 | 工具不执行，本轮收尾 |
| 改工具调用参数 | 改 `response.tool_calls[].arguments` | 工具按新参数执行，循环继续 |
| 拦截非法工具 | 校验 `tool_calls`，换成纯文本 | 工具不执行 |

载荷是 `ModelCallInputs`，此时 `response` 有值：

```rust
pub struct ModelCallInputs {
    pub messages: Vec<serde_json::Value>,
    pub tools: Option<Vec<serde_json::Value>>,
    pub model_context: Option<serde_json::Value>,
    pub response: Option<serde_json::Value>,
}
```

## 怎么写

把 `response` 反序列化成 `AssistantMessage`，改完再写回：

```rust
use openjiuwen_core::models::AssistantMessage;

fn rewrite_response(
    ctx: &mut AgentCallbackContext<'_>,
    f: impl FnOnce(&mut AssistantMessage) -> bool,
) {
    let Some(mut inputs) = model_inputs(ctx) else { return };
    let Some(value) = inputs.response.clone() else { return };
    let Ok(mut message) = serde_json::from_value::<AssistantMessage>(value) else { return };
    if !f(&mut message) {
        return;
    }
    inputs.response = serde_json::to_value(&message).ok();
    ctx.inputs = serde_json::to_value(&inputs).unwrap();
}
```

返回 `bool` 表示「有没有改」的约定只是示例写法，框架不看这个值。

## 三种典型用法

**一、脱敏 / 改写正文。** 只改 `content`，不动工具调用。

```rust
rewrite_response(ctx, |message| {
    let original = message.content_str();
    let masked = redact(&original);
    if masked == original {
        return false;
    }
    message.content = json!(masked);
    true
});
```

**二、掐掉工具调用。** 把整条回复换成纯文本，工具不执行，循环在这一轮结束：

```rust
rewrite_response(ctx, |message| {
    if message.has_tool_calls() {
        *message = AssistantMessage::new("[rail 掐掉工具调用]");
        return true;
    }
    false
});
```

**三、改工具调用参数。** 保留 `tool_calls` 结构，只换 `arguments`，工具按新参数执行，循环照常继续：

```rust
rewrite_response(ctx, |message| {
    let Some(calls) = message.tool_calls.as_mut() else { return false };
    for call in calls.iter_mut() {
        if call.name == "get_weather" {
            call.arguments = r#"{"city":"深圳"}"#.to_string();
            return true;
        }
    }
    false
});
```

## 边界

**一、改写后循环只看最终有没有 `tool_calls`。** 所以「删掉调用」「只改参数」「整条换成文本」三种写法都成立——判断依据是改写后的结果，而不是模型原本给了什么。

**二、参数改写后 transcript 也会更新。** 工具调用记录里存的是改写后的参数，后续轮次看到的一致。

**三、模型调用被跳过时本钩子仍会触发。** 如果 `before_model_call` 已经写了 `response`，`after_model_call` 照样 fire，此时可以再改一次，后改的生效。短路时 `ctx.extra["llm.skipped_by_rail"]` 为 `true`，可据此区分。

**四、模型调用失败时不触发。** 失败走 `on_model_exception`。

## 验证结果

对应 `demo_05_after_model`：

| 场景 | 钩子行为 | 模型调用 | 工具执行 | 最终输出 |
| --- | --- | --- | --- | --- |
| A | 正文脱敏 | 1 | 0 | `请拨打 138****5678 咨询` |
| B | 不改写 | 1 | 0 | 原样（含真实号码） |
| C | 把工具调用换成纯文本 | 1 | 0 | `[rail 掐掉工具调用]` |
| D | 只改工具参数 | 2 | 1 | 工具收到 `深圳`，ReAct 继续 |
| E | 白名单校验工具名 | 1 | 0 | `[blocked] tool delete_file is not allowed` |

C 和 E 的区别：C 是「无条件掐掉所有工具调用」，E 是先校验再决定，只拦白名单外的。

```bash
cargo run --release --bin demo_05_after_model
```

[返回 Rail 指南](Readme.md)
