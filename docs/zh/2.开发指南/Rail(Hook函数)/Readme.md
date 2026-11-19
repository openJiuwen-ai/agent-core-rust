# Rail（Hook 函数）

Rail 是挂到 Agent 上的拦截器：框架在 Agent 生命周期的固定节点触发事件，Rail 在这些节点读写上下文，从而改变这一轮的行为。

本篇是这组指南的索引。每篇对应一个钩子，按「能做什么 / 怎么写 / 边界在哪」组织，示例都可以直接跑。

| 指南 | 钩子 | 能做的事 |
| --- | --- | --- |
| [before_invoke：调用前拦截](before_invoke-调用前拦截.md) | `before_invoke` | 在 Agent 主体启动前整轮短路 |
| [before_model_call：跳过模型调用](before_model_call-跳过模型调用.md) | `before_model_call` | 跳过真实模型调用并注入回复；或改写请求 |
| [before_tool_call：跳过工具执行](before_tool_call-跳过工具执行.md) | `before_tool_call` | 跳过工具执行并注入结果；或改写参数 |
| [after_tool_call：替换工具结果](after_tool_call-替换工具结果.md) | `after_tool_call` | 改写回灌给模型的工具结果 |
| [after_model_call：替换模型回复](after_model_call-替换模型回复.md) | `after_model_call` | 替换回复、删改工具调用 |
| [after_invoke：替换最终结果](after_invoke-替换最终结果.md) | `after_invoke` | 整体替换本次调用的返回值 |
| [on_model_exception：异常处理](on_model_exception-异常处理.md) | `on_model_exception` | 重试模型调用，或给兜底回复 |

接口签名与全部钩子清单见 [AgentRail API](../API文档/core/agents/rail/rail.md)。

## 先建立三个概念

**一、一次 `invoke` 的事件顺序。** 正常完成一轮 ReAct 时，事件按下面的顺序到达：

```text
BeforeInvoke
  └─ 每一轮循环：
       BeforeModelCall → AfterModelCall
       └─ 每个工具调用：BeforeToolCall → AfterToolCall（失败时换成 OnToolException）
AfterInvoke
InvokeCompleted
```

模型调用失败时，`AfterModelCall` 之前会先多一个 `OnModelException`。

**二、两个字段决定「跳过还是改写」。** 钩子拿到的 `AgentCallbackContext` 里，`ctx.inputs` 是本次事件对应的载荷 JSON。同一个字段在不同时机含义不同：

| 字段 | 在「调用前」事件里 | 在「调用后」事件里 |
| --- | --- | --- |
| `inputs.response` | 有值 → 不调用模型，该值当本轮回复 | 读到的是模型真实回复，改写即替换 |
| `inputs.tool_result` / `inputs.tool_msg` | `tool_result` 有值 → 不执行工具 | `tool_msg` 改写才生效，`tool_result` 只读 |

**三、`force_finish` 和「跳过一步」是两回事。**

| 手段 | 作用范围 | 后续 |
| --- | --- | --- |
| 写 `inputs.response` / `inputs.tool_result` | 只跳过当前这一步 | 循环继续：工具照跑、下一轮照进 |
| `ctx.request_force_finish(result)` | 结束整次 `invoke` | 剩余步骤不再执行 |

需要「跳过这一轮模型，但工具照跑、下一轮继续」时用前者；需要「整轮终止并直接给结果」时用后者。两者同时出现时 `force_finish` 优先。

## 写一个 Rail

Rail 是 trait，不能直接构造，需要自己定义结构体并实现关心的方法：

```rust
use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail, AgentCallbackEvent};

struct AuditRail {
    label: String,
}

#[async_trait]
impl AgentRail for AuditRail {
    fn priority(&self) -> i32 {
        50 // 缺省 50，越大越先执行
    }

    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        println!("[{}] tool inputs = {}", self.label, ctx.inputs);
    }
}
```

注册到 Agent：

```rust
use openjiuwen_core::agents::{AgentCard, ReActAgent};

let mut agent = ReActAgent::new(AgentCard::new("demo", "演示", ""));
agent.register_rail(Box::new(AuditRail { label: "audit".into() })).await?;
```

只实现关心的钩子即可，未实现的方法默认是空操作。

**注册方式有两种，别混用：**

- `register_rail(Box<dyn AgentRail>)` —— 本组指南使用的方式。一个 rail 可以同时覆写多个钩子，共享自己的字段状态。
- `register_callback(event, Arc<dyn AgentCallback>, priority)` —— 一个回调只绑定一个事件。适合最简单的观察逻辑。

## 适用范围

本组的短路与改写语义由 `ReActAgent` 的内联循环实现，因此对 `ReActAgent` 以及基于它装配的宿主（`SupervisorAgent`、workflow 的 `ReActAgentComp`）生效。

`DuplexReActAgent` 使用自己的 `ReactLoop`，与本文描述的行为存在差异；`ControllerAgent` 没有模型/工具循环，不触发这些钩子。durable runtime 中模型步复用同一套逻辑（模型短路生效），工具执行不经过 rail（工具短路不适用）。

## 配套示例

这组指南的示例行为与 `jiuwen_callback_demos` 的 `demo_01`–`demo_07` 一一对应。每个 demo 有 A/B/C… 若干场景，每个场景都断言「模型调用次数 / 工具执行次数 / 最终输出」，所以判断某个钩子有没有生效，一律看计数器，不看返回值。

```bash
cargo run --release --bin demo_01_before_invoke
```

[返回开发指南](../Readme.md)
