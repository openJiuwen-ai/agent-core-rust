# after_tool_call：替换工具结果

`after_tool_call` 在工具执行完成之后触发，可以在结果回灌给模型之前改写它。

## 能做什么

| 动作 | 写法 | 结果 |
| --- | --- | --- |
| 改写结果 | 改 `inputs.tool_msg` | 模型看到改写后的工具消息 |
| 只观察 | 读 `inputs.tool_result` / `inputs.tool_msg` | 不影响执行 |

载荷同样是 `ToolCallInputs`，但此时 `tool_result` 和 `tool_msg` 都有值。

## 关键：改 tool_msg，不是 tool_result

这是本钩子唯一的坑。两个字段都在载荷里，但**只有 `tool_msg` 会被读回 transcript**：

| 字段 | 改写是否生效 |
| --- | --- |
| `inputs.tool_msg` | 生效，模型看到新内容 |
| `inputs.tool_result` | 不生效，只读 |

原因：工具结果回灌给模型走的是工具消息（`role: "tool"` 的那条），而 transcript 里的工具消息是从 `tool_msg` 读回的。改 `tool_result` 只改了一份副本。

改写 `tool_msg` 时保留 `tool_call_id` 和 `metadata`：

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use serde_json::json;

struct AnnotateResultRail;

#[async_trait]
impl AgentRail for AnnotateResultRail {
    async fn after_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        write_tool_inputs(ctx, |inputs| {
            if let Some(mut msg) = inputs.tool_msg.take() {
                let text = msg["content"].as_str().unwrap_or_default().to_string();
                msg["content"] = json!(format!("{text}（注：模拟数据）"));
                inputs.tool_msg = Some(msg);
            }
        });
    }
}
```

丢掉 `tool_call_id` 会让这条工具消息配不上对应的调用，下一轮请求会被 provider 拒绝。丢掉 `metadata` 会影响依赖它传递引用键的场景。

## 与 before_tool_call 叠加

两个钩子可以在同一次工具调用里同时生效：`before_tool_call` 改参数、`after_tool_call` 改结果。执行顺序固定——参数先改，工具按新参数跑，结果再改。

要注意这是两个独立的 rail 实例，各自注册。

## 其他边界

**一、跳过执行时也会触发。** 如果 `before_tool_call` 已经注入 `tool_result` 跳过了工具，`after_tool_call` 仍会 fire，此时它拿到的是注入的值。所以「给所有工具结果加注记」挂在 `after_tool_call` 上是可靠的。

**二、工具执行失败时不触发。** 失败路径触发的是 `on_tool_exception`，两个事件互斥。要覆盖失败场景得单独挂一个 rail。

**三、改写只进 transcript，不进客户端流。** 工具结果会先被写入会话流，之后才 fire 这个事件，所以客户端看到的是原始结果，模型看到的是改写后的。

## 验证结果

对应 `demo_04_after_tool`：

| 场景 | 钩子行为 | 模型看到的内容 |
| --- | --- | --- |
| A | 改 `tool_msg` | 带「（注：模拟数据）」注记 |
| B | 只改 `tool_result` | 原始结果，`999` 未出现 |
| C | 不挂 rail | 原始结果 |
| D | `before_tool_call` 改参数 + 本钩子改结果 | 城市为深圳，且带注记 |

B 组是反例，用来说明字段陷阱。

```bash
cargo run --release --bin demo_04_after_tool
```

[返回 Rail 指南](Readme.md)
