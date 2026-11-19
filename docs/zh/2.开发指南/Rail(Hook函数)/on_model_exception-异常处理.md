# on_model_exception：异常处理

`on_model_exception` 在模型调用失败后触发。三条出路：**重试**、**给兜底回复**、**放行错误**。

## 能做什么

| 动作 | 写法 | 结果 |
| --- | --- | --- |
| 重试 | `ctx.request_retry(delay_seconds)` | 重新调用模型 |
| 兜底回复 | 写 `inputs.response` | 吞掉异常，该响应作为本轮回复 |
| 观察 / 放行 | 什么都不做 | 异常原样上抛 |

载荷是 `ModelCallInputs`（`response` 此时为 `None`）。异常信息在 `ctx.exception`，当前重试次数在 `ctx.retry_attempt`（从 0 起）。

## 重试

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};

struct RetryRail;

#[async_trait]
impl AgentRail for RetryRail {
    async fn on_model_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.request_retry(0.0); // 秒；0 表示立即重试
    }
}
```

`request_retry` 会让框架真正再调一次模型，并把 `retry_attempt` 加一。

**重试没有内置上限。** 每次都无条件 `request_retry` 会一直重试下去。必须由 rail 自己按次数收手：

```rust
async fn on_model_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
    if ctx.retry_attempt < 2 {
        ctx.request_retry(0.0);
    }
    // 达到上限后不再请求，异常继续上抛
}
```

## 兜底回复

写 `response` 就吞掉异常，把该响应当作本轮模型回复：

```rust
use openjiuwen_core::models::AssistantMessage;

if let Some(mut inputs) = model_inputs(ctx) {
    inputs.response =
        serde_json::to_value(AssistantMessage::new("[rail 兜底回复]")).ok();
    ctx.inputs = serde_json::to_value(&inputs).unwrap();
}
```

之后走正常成功路径：`after_model_call` 仍会触发，工具照常执行，循环继续。

## 优先级

三种处理同时出现时的顺序：

```text
兜底回复 > request_retry > 原样上抛
```

理由：兜底回复是终态决策，重试是「再试一次」。rail 既然给了回复，就说明它已经不打算再试了。

想要「先重试两次，还不行再兜底」，在同一个 rail 里按 `retry_attempt` 分支即可——前两次请求重试，第三次写 `response`。

## 边界

**一、兜底后 `ctx.exception` 会被清空。** 已经恢复成功，不该把异常泄漏给后续钩子。

**二、兜底时会写 `ctx.extra["model.exception.handled"] = true`。** 下游钩子可据此判断本轮是恢复过的。

**三、`force_finish` 在这里不生效。** 异常分支只认兜底回复和重试，`force_finish` 标志不会被消费。

**四、重试次数用尽后仍会触发 `after_model_call`。** 每个 attempt 结束时都会 fire，异常路径也不例外。

## 验证结果

对应 `demo_07_on_model_exception`（模型第 0 次调用抛错，模拟 503）：

| 场景 | 钩子行为 | 模型调用 | 工具执行 | 结果 |
| --- | --- | --- | --- | --- |
| A | 不挂 rail | 1 | 0 | 上抛错误 |
| B | 只观察 | 1 | 0 | 上抛错误 |
| C | `request_retry` | 3 | 1 | 正常返回 |
| D | 重试 2 次后放行 | 3 | 0 | 上抛错误 |
| E | 写兜底回复 | 1 | 0 | `[rail 兜底回复]` |

C 组的 3 次是：失败 1 次 + 重试 1 次 + 工具执行后的总结 1 次。D 组证明重试上限确实由 rail 控制。

```bash
cargo run --release --bin demo_07_on_model_exception
```

[返回 Rail 指南](Readme.md)
