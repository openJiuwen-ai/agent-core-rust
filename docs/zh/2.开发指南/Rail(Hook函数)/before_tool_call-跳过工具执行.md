# before_tool_call：跳过工具执行

`before_tool_call` 在每个工具调用之前触发。它可以**改写参数**，也可以**跳过工具执行并注入结果**。

## 能做什么

| 动作 | 写法 | 结果 |
| --- | --- | --- |
| 跳过执行、注入结果 | 写 `inputs.tool_result`（任意非 null JSON） | 工具不运行，该值作为工具结果 |
| 改写参数 | 改 `inputs.tool_args` | 工具按新参数执行 |
| 改写工具名 | 改 `inputs.tool_name` | 调用换成另一个工具 |
| 整轮终止 | `ctx.request_force_finish(result)` | 结束整次 invoke |

载荷是 `ToolCallInputs`：

```rust
pub struct ToolCallInputs {
    pub tool_call: Option<serde_json::Value>,
    pub tool_name: String,
    pub tool_args: serde_json::Value,
    pub tool_result: Option<serde_json::Value>, // 调用前为 None
    pub tool_msg: Option<serde_json::Value>,    // 调用前为 None
}
```

## 跳过执行：写 tool_result

只要 `tool_result` 是非 null 值，工具就不执行，该值直接成为本次调用的结果：

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

struct BlockToolRail;

#[async_trait]
impl AgentRail for BlockToolRail {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        write_tool_inputs(ctx, |inputs| {
            inputs.tool_result = Some(json!({"error": "blocked", "skipped": true}));
        });
    }
}
```

`write_tool_inputs(ctx, f)` 是示例 crate 提供的辅助函数，等价于把 `ctx.inputs` 反序列化成 `ToolCallInputs`、改完再写回。直接写也可以：

```rust
let mut inputs = tool_inputs(ctx);
inputs.tool_result = Some(json!({"blocked": true}));
ctx.inputs = json!(inputs);
```

**要「跳过且结果为空」就显式写 `{}`。** 判据是「非 null」，写 `{}` 是合法的跳过；不写或写 `null` 则工具照常执行。

跳过之后：

1. 框架用注入值合成一条工具消息，补齐与 assistant 消息里 `tool_call` 配对的 `id`；
2. 触发 `after_tool_call`（**不是** `on_tool_exception`）；
3. 进入下一轮，模型基于这个结果做总结。

第 1 步不能省：跳过执行却不产生工具消息，下一轮请求会因为「未应答的 tool_call」被 provider 拒绝。

**注入 `{"error": ...}` 形状的值也算跳过，不算异常。** 工具根本没运行，`on_tool_exception` 不该被触发。这样「在 `on_tool_exception` 里发错误卡片」的既有逻辑不会误报。

## 改写参数

不写 `tool_result` 时工具照常执行，只是入参变了：

```rust
let mut inputs = tool_inputs(ctx);
inputs.tool_args = json!({"city": "深圳"});
ctx.inputs = json!(inputs);
```

改写只影响本次执行，transcript 里记录的工具调用参数也会同步更新。

## 三个易错点

**一、`_skip_tool` 不是公开契约。** 它是 duplex 链路内部的约定，`ReActAgent` 不认。往 `ctx.extra` 里写 `_skip_tool` 不会让工具跳过。

**二、写 `tool_result` 必须发生在 `BeforeToolCall` 这轮。** 每次 fire 都用固定载荷整体重建 `ctx.inputs`，在更早的事件里写的值会被覆盖。

**三、`force_finish` 不等于跳过工具。** 它结束整次 invoke：剩余工具不执行、模型不再被调用、也拿不到工具结果。需要「跳过这个工具但让模型继续」时写 `tool_result`。

| | 写 `tool_result` | `request_force_finish` |
| --- | --- | --- |
| 工具执行 | 否 | 否 |
| 模型后续调用 | 有（拿结果做总结） | 无 |
| 整次 invoke | 继续 | 立即结束 |

## 事件链

每个工具调用**只发一次**事件：

| 路径 | 触发事件 |
| --- | --- |
| 执行成功 | `after_tool_call` |
| 执行失败 | `on_tool_exception` |
| 跳过执行 | `after_tool_call` |
| `force_finish` 置位 | 不发后续事件，剩余工具不执行 |

所以「要覆盖全部工具结果（成功 + 跳过）」挂 `after_tool_call`；「要感知真实执行错误」挂 `on_tool_exception`。

## 验证结果

对应 `demo_03_before_tool`：

| 场景 | 钩子行为 | 工具执行 | 模型调用 | 说明 |
| --- | --- | --- | --- | --- |
| A | 注入 `tool_result` | 0 | 2 | 第二轮模型看到注入结果并总结 |
| B | 写 `_skip_tool` | 1 | — | 不生效，工具照常执行 |
| C | 只改 `tool_args` | 1 | — | 工具收到 `深圳` |
| D | 不挂 rail | 1 | — | 基线 |
| E | `force_finish` | 0 | 1 | 整次结束，结果不再交回模型 |

```bash
cargo run --release --bin demo_03_before_tool
```

[返回 Rail 指南](Readme.md)
