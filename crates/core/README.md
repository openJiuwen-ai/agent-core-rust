# openjiuwen-core

openJiuwen Core 的 Rust 实现 —— 面向大语言模型应用与 Agent 的**可嵌入运行时**。
本 crate 是纯 Rust 库：其他 Rust 应用直接以依赖形式集成，无需任何 FFI 层。

- **ReAct Agent、Duplex Agent、Workflow、Multi-Agent** 的运行时与编排；
- **模型客户端**（OpenAI 兼容接口及多家 provider）、消息与流式输出处理；
- **工具与 MCP**：函数工具与 Model Context Protocol 客户端；
- **A2A（Agent2Agent）** 客户端、服务端与流式事件映射；
- **会话 / 上下文 / 检查点**：消息历史、上下文压缩、内存与 SQLite 持久化；
- **并行图执行**（Pregel）与分布式 Runner。

## 安装

```toml
[dependencies]
openjiuwen-core = "0.1"
tokio = { version = "1", features = ["full"] }
serde_json = "1"
```

开发期也可以直接指向仓库（`rev` 可锁定任一提交）：

```toml
[dependencies]
openjiuwen-core = { git = "https://gitcode.com/openJiuwen/agent-core-rust", branch = "main" }
```

在同一 workspace 中，如果依赖方的 `Cargo.toml` 位于 `crates/<consumer>/`，可用路径依赖：

```toml
openjiuwen-core = { path = "../core" }
```

**MSRV：Rust 1.86**（trait upcasting coercion 稳定版，core 有真依赖）。

## 快速上手

```rust
use openjiuwen_core::agents::{AgentCard, ReActAgent, ReActConfig};
use openjiuwen_core::runner::{AgentRef, Runner};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = ReActConfig::new();
    config
        .configure_model_client(
            &std::env::var("MODEL_PROVIDER").unwrap_or_else(|_| "OpenAI".into()),
            &std::env::var("API_KEY")?,
            &std::env::var("API_BASE")?,
            &std::env::var("MODEL_NAME")?,
            true,
        )
        .configure_max_iterations(5)
        .configure_prompt_template(vec![json!({
            "role": "system",
            "content": "你是一名简洁的 AI 助手。请直接回答用户问题。"
        })]);

    let card = AgentCard::new("hello_react_agent", "Hello ReAct Agent", "使用大语言模型生成文本");
    let mut agent = ReActAgent::new(card);
    agent.configure(config);

    let result = Runner::run_agent(
        AgentRef::Instance(Box::new(agent)),
        json!({"query": "请讲一个不超过 20 个字的笑话"}),
        None,
    )
    .await;

    match result.get_value() {
        Some(value) => println!(">>> {}", value.get("output").and_then(|v| v.as_str()).unwrap_or_default()),
        None => eprintln!("error: {:?}", result.get_error()),
    }
    Ok(())
}
```

`API_KEY` / `API_BASE` / `MODEL_NAME` 通过环境变量注入；请勿把密钥写进代码或提交到仓库。

更多可运行示例见 `examples/`（A2A 服务端、插件加载、天气 Agent 等）：
`cargo run -p openjiuwen-core --example weather_agent_demo`。

## 模块组织

公开面按层划分，自上而下为：`runner`（执行入口）、`agents`（Agent 门面）、
`duplexagent` / `multi_agent` / `workflow`、`controller` / `graph`、
`session` / `context` / `memory`、`tools` / `models` / `store` /
`sys_operation` / `plugin`，以及 `common`。模块树具有强制的单向依赖规则，
由 `tests/arch_*.rs` 中的分层门禁守护（`cargo test` 即跑）。

`agent_base`、`react_agent`、`controller_agent` 通过 `agents` 公开类型，例如
`agents::{ReActAgent, ReActConfig, AgentCard}`。`ReActAgentConfig` 是 `ReActConfig` 的已弃用别名。

启用 `duplex_core` 后，双工接口由 `duplex_agent.rs` 通过 `openjiuwen_core::duplexagent` 公开。
[逐文件清单](../../docs/architecture/duplex-java-rust.csv)列出 156 个 Java 主源码及其 Rust 主实现。[宿主清单](../../docs/architecture/duplex-java-host-rust.csv)标明共享的 Java 代码和端侧适配。Java `foundation` 的组件按职责放在 `common/`、`models/`、`context/`、`controller/` 和 `agent_base/`。
`duplex_agent/duplex/agent/` 组装 `DuplexReActAgent` 和输出端点。SDK 与设备都通过 `open_session`、`Session::submit` 将输入交给同一套会话引擎。音频端口位于 `duplex/voice/`，文本和语音宿主策略位于 `duplex/host/`。
`DuplexReActAgent` 实现 `agents::BaseAgent`。通过 `agent_factory()` 注册到 Runner 后，A2A Server 可按相同 ID 调用。三种入口共用会话引擎，详见[双工 Agent 接入](../../docs/zh/2.开发指南/API文档/core/duplexagent/duplexagent.md)。

## Rust 编译特性与功能裁剪

一级、二级 feature 的完整清单、`l0/l1/l2/full` 档位对照、实际裁剪边界和多语言绑定差异，见[Rust 编译特性与功能裁剪](../../docs/architecture/rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)（[English](../../docs/architecture/rust编译特性与功能裁剪/en/Rust编译特性与功能裁剪.md)）。默认启用 `full` 与 `max_level_debug`；选择精简档位需要关闭默认 feature。

## 编译特性：日志级别

六个日志特性**互斥**，各自设定**编译期**日志封顶，未选中的级别会被编译期裁掉
（零运行时开销）。默认 `max_level_debug`。

| 特性 | 含义 |
|---|---|
| `max_level_off` | 不编译任何日志 |
| `max_level_error` / `max_level_warn` / `max_level_info` | 只编译该级别及以上 |
| `max_level_debug` | **默认** |
| `max_level_trace` | 最详细 |

生产构建建议显式关掉默认特性：

```bash
cargo build -p openjiuwen-core --locked --release --no-default-features --features full,max_level_info
```

⚠️ **不要同时开启多个级别**：Cargo 会合并所有依赖方启用的 feature，
多个互斥的 `max_level_*` 会导致 `log` 编译报错。选择其他级别时必须写
`--no-default-features`，并显式保留需要的功能档位（如 `full`），避免默认的
`max_level_debug` 与所选级别同时启用。运行时仍可用 `RUST_LOG`
进一步压低，但**不可能**超过编译期封顶。

## 相关 crate

| crate | 说明 |
|---|---|
| `openjiuwen-jni` | JNI 绑定，产出 Java 原生库 `jiuwenrust_jni` |
| `openjiuwen-memory-jni` | 长期记忆专用 JNI 绑定 |
| `openjiuwen-napi` | NAPI 绑定，产出 HarmonyOS/ArkTS 原生模块 |
| `openjiuwen-py` | PyO3 绑定，产出 Python 包 `openjiuwen_py` |

这些绑定 crate 各自独立发布，**不是**本 crate 的依赖。

## 测试

```bash
cargo test -p openjiuwen-core
```

除常规用例，还会执行七个分层架构门禁（`tests/arch_*.rs`），校验模块依赖方向。

## 许可证

Apache License 2.0 —— 见 [LICENSE](LICENSE)，三方声明见仓库根目录 [Open_Source_Software_Notice.txt](../../Open_Source_Software_Notice.txt)。

本项目提供 Agent 与工作流编排能力，不内置任何具体 AI 模型。将模型接入具体业务
场景时，使用者应自行承担数据安全、内容安全、许可及适用法律法规（包括欧盟
《人工智能法案》）要求下的合规责任。
