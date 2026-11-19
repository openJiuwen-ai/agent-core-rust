# before_invoke：调用前拦截

`before_invoke` 在 Agent 主体启动之前触发，是唯一能在「模型一次都没调用」的时候就结束整轮的钩子。

## 能做什么

| 动作 | 写法 | 结果 |
| --- | --- | --- |
| 整轮短路 | `ctx.request_force_finish(result)` | 跳过整个 ReAct 循环，`result` 直接作为返回值 |
| 观察 / 记录 | 读 `ctx.inputs`、`ctx.invocation` | 不影响执行 |
| 终止 | 返回 `Err` | 本次 `invoke` 立即失败 |

`before_invoke` 的载荷是 `InvokeInputs`：

```rust
pub struct InvokeInputs {
    pub query: Option<String>,
    pub query_payload: Option<serde_json::Value>,
    pub conversation_id: Option<String>,
    pub result: Option<serde_json::Value>, // 调用前为 None
}
```

除了 `ctx.inputs`，原始 query 还可以从 `ctx.invocation.query` 读到。

## 怎么写

按关键词拦截。定义 rail 时只覆写这一个钩子：

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

const BLOCKED_TERM: &str = "机密";

struct BlockSensitiveRail;

#[async_trait]
impl AgentRail for BlockSensitiveRail {
    async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        let query = ctx.invocation.query.clone().unwrap_or_default();
        if query.contains(BLOCKED_TERM) {
            ctx.request_force_finish(json!({
                "output": "[rail 拦截]",
                "result_type": "answer",
            }));
        }
    }
}

agent.register_rail(Box::new(BlockSensitiveRail)).await?;
```

`result` 的 JSON 形状要和正常返回一致：`{"output": ..., "result_type": "answer"}`。上游按 `output` 取最终答复，形状不对会拿到空字符串。

## 边界

**一、短路之后仍会触发 `after_invoke` 和 `invoke_completed`。** 所以把「统一清理」「上报」这类逻辑挂在后两个钩子上，不会因为被拦截而漏掉。这一点和 ADK 不同：ADK 的 `before_agent` 返回内容后不再触发 `after_agent`。

**二、`before_invoke` 里没有「跳过这一步」的概念。** 它面对的是整轮调用，只能用 `force_finish` 终止。真正的步骤级短路在 `before_model_call` / `before_tool_call`。

**三、`ctx.inputs.result` 在这里是 `None`。** 调用还没发生，没有结果可读。

## 验证结果

对应 `demo_01_before_invoke`：

| 场景 | 钩子行为 | 模型调用 | 工具执行 | 最终输出 |
| --- | --- | --- | --- | --- |
| A | 命中拦截词，`force_finish` | 0 | 0 | `[rail 拦截]` |
| B | 不拦截 | 2 | 1 | 模型答案 |
| C | 不挂 rail | 2 | 1 | 模型答案 |

A 组模型 0 次、工具 0 次，说明 Agent 主体确实没跑；B、C 组证明不拦截时行为与基线一致。

```bash
cargo run --release --bin demo_01_before_invoke
```

[返回 Rail 指南](Readme.md)
