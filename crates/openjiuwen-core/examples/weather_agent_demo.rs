//! 使用支持工具调用的 OpenAI 兼容模型服务；天气数据仅供演示。
//! 如需运行，复制到 crates/openjiuwen-core/examples/weather_agent_demo.rs，
//! 设置 MODEL_PROVIDER（可选）、API_KEY、API_BASE、MODEL_NAME，然后运行：
//! cargo run --locked -p openjiuwen-core --example weather_agent_demo

use openjiuwen_core::{
    foundation::tool::{LocalFunction, ToolCard},
    runner::runner::{AgentRef, Runner},
    session::session::create_agent_session,
    single_agent::{
        agent_card::AgentCard, base::BaseAgent, react_agent::ReActAgent,
        react_agent_config::ReActAgentConfig,
    },
};
use serde_json::json;
use std::{env, sync::Arc};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 1. 配置模型；服务需支持 OpenAI-compatible tool calling。
    let provider = env::var("MODEL_PROVIDER").unwrap_or_else(|_| "OpenAI".into());
    let mut config = ReActAgentConfig::new();
    config
        .configure_model_client(
            &provider, &env::var("API_KEY")?, &env::var("API_BASE")?,
            &env::var("MODEL_NAME")?, true,
        )
        .configure_max_iterations(5)
        .configure_prompt_template(vec![json!({
            "role": "system",
            "content": "你是天气助手。回答天气问题前必须调用 get_weather。明确说明工具结果是演示数据，不是实时天气。"
        })]);
    let mut agent = ReActAgent::new(AgentCard::new(
        "weather_agent",
        "天气助手",
        "演示模型与工具协作",
    ));
    agent.configure(config);

    // 2. ToolCard 向模型描述能力；LocalFunction 提供真正执行的函数。
    let card =
        ToolCard::new("weather_tool", "get_weather", "返回指定城市的模拟天气").with_params(json!({
            "type": "object",
            "properties": {"city": {"type": "string", "description": "城市名"}},
            "required": ["city"],
            // 当前 AbilityManager 会注入 _ojw_host_tool_call_id 等宿主元数据。
            // LocalFunction 也会校验运行时参数，因此需允许附加字段。
            "additionalProperties": true
        }));
    let tool = LocalFunction::new(card, |args| {
        println!("[tool] get_weather(city={})", args["city"]);
        let result = json!({
            "city": args["city"], "weather": "晴", "temperature_c": 26,
            "data_source": "mock_demo"
        });
        println!("[tool] result={result}");
        Ok(result)
    });
    // add_tool 同时注册工具元数据和可执行实例；仅 add(card) 不提供函数实现。
    agent.ability_manager_mut().add_tool(Arc::new(tool));

    // 3. 单轮教学示例显式创建会话；不是跨轮历史持久化验证。
    let session = create_agent_session(Some("weather-demo-001"), Some("weather_agent"));
    let result = Runner::run_agent(
        AgentRef::Instance(Box::new(agent)),
        json!({"query": "北京天气怎么样？适合散步吗？"}),
        Some(session),
    )
    .await;
    if let Some(value) = result.get_value() {
        println!("{}", serde_json::to_string_pretty(value)?);
    } else if let Some(error) = result.get_error() {
        return Err(std::io::Error::other(error.to_string()).into());
    }
    Ok(())
}
