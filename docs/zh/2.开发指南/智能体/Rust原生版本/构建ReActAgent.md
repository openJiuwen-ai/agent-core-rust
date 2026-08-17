# 构建 ReActAgent

`ReActAgent` 按照“思考（Reasoning）→ 行动（Acting）→ 观察（Observation）”循环工作：模型先根据用户问题决定是否调用工具，工具返回结果后再继续推理，直到生成最终答案或达到最大迭代次数。

本文以“天气查询助手”为例，展示从提示词、工具到 Agent 运行的完整组装过程。完成本示例后，你可以将天气工具替换为知识库检索、数据库查询或业务 HTTP 服务。

## 应用设计流程

一次 ReAct 请求包含以下三个阶段：

1. **思考（Thought）**：模型读取用户问题和当前上下文，判断是否需要工具，并生成下一步计划。
2. **行动（Action）**：如果模型返回工具调用，Agent 根据工具名称和参数执行对应工具。
3. **观察（Observation）**：工具结果追加到上下文，Agent 再次调用模型；如果模型不再请求工具，则把模型内容作为最终答案。

因此，工具不是独立于 Agent 的旁路组件，而是 ReAct 循环中会被模型选择、执行并反馈的能力节点。

Rust 版本的典型组装顺序是：

1. 创建 `AgentCard`；
2. 创建并配置 `ReActAgentConfig`；
3. 构造 `ReActAgent` 并调用 `configure`；
4. 将工具实例注册到 Agent 的 `BaseAbilityManager`；
5. 通过 `invoke` 或 `Runner::run_agent` 执行。

![Rust 原生 ReActAgent 执行流程](../../../images/react-agent.svg)

图中从左到右表示一次请求的主路径；顶部回路表示工具结果写回上下文后继续下一轮模型推理，底部路径表示模型无需工具时直接生成最终答案。

## 前置准备

项目中直接使用核心 crate 时，确保依赖包含 `openjiuwen-core`、`serde_json` 和 Tokio。模型配置建议使用环境变量：

```powershell
$env:MODEL_PROVIDER = "OpenAI"
$env:API_BASE = "https://api.openai.com/v1"
$env:API_KEY = "your-api-key"
$env:MODEL_NAME = "gpt-4o-mini"
```

## 创建 AgentCard

`AgentCard` 保存 Agent 的 ID、名称和描述，也可以附加输入/输出 JSON Schema：

```rust
use openjiuwen_core::single_agent::agent_card::AgentCard;
use serde_json::json;

let mut card = AgentCard::new(
    "weather-react-agent",
    "Weather ReAct Agent",
    "通过工具查询天气并生成回答",
);
card.set_input_params(Some(json!({
    "type": "object",
    "properties": {"query": {"type": "string"}},
    "required": ["query"]
})));
```

## 配置模型和提示词

### 创建系统提示词

系统提示词用于设定 Agent 的角色、任务目标和约束。例如天气助手可以要求模型在缺少日期时使用当前日期，并优先调用天气工具：

```rust
let system_prompt = "你是一个天气助手。需要查询实时天气时调用 get_weather；\
如果用户没有提供日期，先说明将查询今天的天气；工具返回结果后用简洁中文回答。";
```

提示词模板会作为 `role = system` 的消息进入上下文。需要动态填充日期、用户偏好等变量时，可先使用 [Rust 原生提示词模板](../../基础功能/Rust原生版本/填充提示词模板.md) 生成字符串。

`ReActAgentConfig::configure_model_client` 会同时设置 provider、API 地址、API Key、模型名称和 TLS 校验，并创建底层的 `ModelClientConfig`/`ModelRequestConfig`：

```rust
use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;
use serde_json::json;

let provider = std::env::var("MODEL_PROVIDER")
    .unwrap_or_else(|_| "OpenAI".to_string());
let api_key = std::env::var("API_KEY")?;
let api_base = std::env::var("API_BASE")?;
let model_name = std::env::var("MODEL_NAME")?;

let mut config = ReActAgentConfig::new();
config
    .configure_model_client(
        &provider,
        &api_key,
        &api_base,
        &model_name,
        true,
    )
    .configure_max_iterations(6)
    .configure_prompt_template(vec![json!({
        "role": "system",
        "content": system_prompt,
    })]);
```

常用配置方法如下：

| 方法 | 作用 |
| --- | --- |
| `configure_model_client` | 设置模型连接和默认模型 |
| `configure_model_client_full` | 额外设置 CA 证书和请求头 |
| `configure_model` | 只修改模型名称 |
| `configure_model_provider` | 修改 provider、API Key 和 API 地址 |
| `configure_prompt_template` | 设置系统消息模板列表 |
| `configure_max_iterations` | 设置 ReAct 最大循环次数，默认 5 |
| `configure_context_engine` | 设置上下文窗口和重载策略 |
| `configure_custom_headers` | 为模型请求增加自定义请求头 |

如果已经有底层模型对象，也可以先用 `Model::new` 创建它，再通过 `agent.set_llm(Some(model))` 注入。通常推荐让 Agent 根据配置懒加载模型。

## 注册工具

工具需要实现 `Tool`，最简单的方式是使用 `LocalFunction`。`BaseAbilityManager::add_tool` 会同时注册工具描述和可执行实例：

```rust
use std::sync::Arc;
use openjiuwen_core::foundation::tool::{LocalFunction, ToolCard};
use openjiuwen_core::single_agent::base::BaseAgent;
use serde_json::json;

let weather_card = ToolCard::new(
    "weather",
    "get_weather",
    "查询指定城市的天气",
).with_params(json!({
    "type": "object",
    "properties": {
        "city": {"type": "string", "description": "城市名称"}
    },
    "required": ["city"]
}));

let weather = Arc::new(LocalFunction::new(weather_card, |inputs| {
    let city = inputs["city"].as_str().unwrap_or("未知城市");
    Ok(json!({"city": city, "condition": "晴", "temperature": "22℃"}))
}));

// 下面的 agent 已在下一节创建；此处将工具加入 Agent 能力列表。
agent.ability_manager_mut().add_tool(weather);
```

也可以使用 [Rust 原生版自定义工具](../../基础功能/Rust原生版本/自定义工具.md) 中介绍的 `RestfulApi` 或 MCP 工具。只有加入 Agent 能力管理器的工具才会出现在发给模型的 `tools` 列表中。

## 创建并配置 ReActAgent

```rust
use openjiuwen_core::single_agent::agent_card::AgentCard;
use openjiuwen_core::single_agent::react_agent::ReActAgent;

let card = AgentCard::new(
    "weather-react-agent",
    "Weather ReAct Agent",
    "通过工具查询天气并生成回答",
);
let mut agent = ReActAgent::new(card);
agent.configure(config);
```

`configure` 会重建 Prompt Builder、上下文引擎，并在模型连接配置发生变化时清除已缓存的模型实例。配置完成后再注册工具即可。

## 非流式运行

`BaseAgent::invoke` 接收 JSON 输入，约定用户问题放在 `query` 字段；可选的 `conversation_id` 用于复用会话：

```rust
use openjiuwen_core::single_agent::base::BaseAgent;
use serde_json::json;

let result = agent
    .invoke(json!({
        "query": "北京今天的天气怎么样？",
        "conversation_id": "weather-demo-001"
    }), None)
    .await?;

println!("最终答案：{}", result["output"]);
```

返回对象通常包含 `output` 和 `result_type` 字段。`result_type` 为 `answer` 时表示正常完成；模型调用或工具执行失败时会返回错误。

例如用户输入“查询北京今天的天气”，当工具返回晴天和温度后，最终输出可以是：

```text
北京今天晴，气温 22℃。适合外出，建议根据体感温度适当增减衣物。
```

也可以交给 `Runner` 管理 Agent 所有权：

```rust
use openjiuwen_core::runner::runner::{AgentRef, Runner};

let result = Runner::run_agent(
    AgentRef::Instance(Box::new(agent)),
    json!({"query": "查询杭州天气"}),
    None,
).await;

if let Some(value) = result.get_value() {
    println!("{}", value["output"]);
} else if let Some(error) = result.get_error() {
    eprintln!("Agent 执行失败：{}", error);
}
```

`Runner::run_agent` 会接管传入的 `Box<dyn BaseAgent>`，调用结束后 Agent 由 Runner 释放。

## 流式运行

`BaseAgent::stream` 接收 `Box<Self>`，返回 `OutputSchema` 异步流。它适合通过 Runner 或绑定层向前端转发增量结果：

```rust
use futures::StreamExt;
use openjiuwen_core::single_agent::base::BaseAgent;

let mut output_stream = Box::new(agent)
    .stream(json!({"query": "查询上海天气"}), None);

while let Some(frame) = output_stream.next().await {
    println!("{}", frame.payload);
}
```

流式调用会消耗 Agent 所有权；如果还要复用同一个 Agent，请为每次调用创建新的实例，或使用应用层的 `Arc<Mutex<ReActAgent>>` 管理并发访问。

## 运行生命周期和注意事项

- 模型只在第一次调用时懒加载；缺少 `model_client_config` 会在调用时返回 `MODEL_SERVICE_CONFIG_ERROR`。
- `max_iterations` 用于限制模型与工具之间的循环，设置过小可能导致任务未完成。
- 工具实例需要保留在 Agent 能力管理器中；仅构造 `ToolCard` 不会提供实际执行逻辑。
- 使用同一个 `conversation_id` 可以让上下文引擎和检查点恢复历史；生产环境应配置合适的 Checkpointer。
- 不要把 API Key 写入 `AgentCard`、源码或日志，优先使用环境变量和密钥管理服务。

## 完整示例

下面的示例把配置、工具注册和调用串成一条可复制的主流程；RESTful API 和 MCP 工具只需要替换 `LocalFunction` 注册部分即可。

```rust
use std::sync::Arc;
use openjiuwen_core::foundation::tool::{LocalFunction, ToolCard};
use openjiuwen_core::single_agent::agent_card::AgentCard;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::react_agent::ReActAgent;
use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;
use serde_json::{json, Value};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let card = AgentCard::new(
        "weather-react-agent",
        "Weather ReAct Agent",
        "通过工具查询天气并生成回答",
    );

    let mut config = ReActAgentConfig::new();
    config
        .configure_model_client(
            &std::env::var("MODEL_PROVIDER")?,
            &std::env::var("API_KEY")?,
            &std::env::var("API_BASE")?,
            &std::env::var("MODEL_NAME")?,
            true,
        )
        .configure_max_iterations(6)
        .configure_prompt_template(vec![json!({
            "role": "system",
            "content": "你是天气助手，需要时调用 get_weather。",
        })]);

    let mut agent = ReActAgent::new(card);
    agent.configure(config);

    let tool_card = ToolCard::new("weather", "get_weather", "查询城市天气")
        .with_params(json!({
            "type": "object",
            "properties": {"city": {"type": "string"}},
            "required": ["city"]
        }));
    let weather = Arc::new(LocalFunction::new(tool_card, |inputs| {
        let city = inputs["city"].as_str().unwrap_or("未知城市");
        Ok(json!({"city": city, "condition": "晴", "temperature": "22℃"}))
    }));
    agent.ability_manager_mut().add_tool(weather);

    let result = agent.invoke(
        json!({"query": "查询北京今天的天气", "conversation_id": "weather-001"}),
        None,
    ).await?;
    println!("{}", result["output"].as_str().unwrap_or(""));
    Ok(())
}
```
