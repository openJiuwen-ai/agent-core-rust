# after_invoke：替换最终结果

`after_invoke` 在 ReAct 循环结束后、结果返回给调用方之前触发。它可以**整体替换**本次调用的返回值。

## 能做什么

| 动作 | 写法 | 结果 |
| --- | --- | --- |
| 整体替换结果 | `ctx.request_force_finish(result)` | 返回值换成 `result` |
| 只观察 | 读 `ctx.inputs["result"]` | 不影响返回 |

载荷是 `InvokeInputs`，此时 `result` 有值：

```rust
pub struct InvokeInputs {
    pub query: Option<String>,
    pub query_payload: Option<serde_json::Value>,
    pub conversation_id: Option<String>,
    pub result: Option<serde_json::Value>,
}
```

模型产出的原始结果在 `ctx.inputs["result"]["output"]`。

## 怎么写

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

struct ReplaceFinalRail;

#[async_trait]
impl AgentRail for ReplaceFinalRail {
    async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        let original = ctx.inputs["result"]["output"]
            .as_str()
            .unwrap_or("")
            .to_string();
        println!("原始答案：{original}");

        ctx.request_force_finish(json!({
            "output": "[rail 替换后的最终结果]",
            "result_type": "answer",
        }));
    }
}
```

同样地，`result` 的形状要和正常返回一致（`output` + `result_type`）。

## 与其他钩子的区别

这是唯一能改「最终返回值」的钩子。前面几个改的是中间产物：

| 钩子 | 改的东西 | 之后还会发生什么 |
| --- | --- | --- |
| `after_model_call` | 这一轮模型回复 | 工具执行、下一轮 |
| `after_tool_call` | 工具结果 | 下一轮模型调用 |
| `before_invoke` | 还没开始 | 整个循环 |
| `after_invoke` | 最终返回值 | 只剩 `invoke_completed` |

## 边界

**一、替换之后 `invoke_completed` 仍会触发，且看到的是替换后的值。** 所以「上报最终结果」挂在 `invoke_completed` 上是可靠的。反过来，`invoke_completed` 里再 `force_finish` 没有效果——后面没有检查点会消费它。

**二、模型和工具在这里已经跑完了。** 替换结果不会减少实际调用次数。

**三、和 `before_invoke` 的区别不只是时机。** `before_invoke` 短路后模型一次都不会调用；`after_invoke` 替换时开销已经产生，它的价值在于「改出口」而不是「省调用」。

## 验证结果

对应 `demo_06_after_invoke`：

| 场景 | 钩子行为 | 模型调用 | 工具执行 | 最终输出 |
| --- | --- | --- | --- | --- |
| A | `force_finish` 替换结果 | 2 | 1 | `[rail 替换后的最终结果]` |
| B | 只观察 | 2 | 1 | 模型的原始答案 |

两组都验证了 `invoke_completed` 被触发；A 组还验证了它看到的是替换后的值。

```bash
cargo run --release --bin demo_06_after_invoke
```

[返回 Rail 指南](Readme.md)
