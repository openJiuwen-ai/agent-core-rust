# 构建 DuplexAgent

车载助手收到“温度调到 22 度”后，用户可能接着说“再高一度”。同一智能体实例和会话 ID 能让两次请求共享已提交的历史。应用可以逐帧读取模型回答，也可以交给轮次运行时管理打断和工具返回。

## 创建项目

在仓库根目录新建一个示例项目，使用 Rust 2021 和仓库支持的工具链。将以下内容保存为该项目的 `Cargo.toml`。

```toml
[package]
name = "local-duplex"
version = "0.1.0"
edition = "2021"

[workspace]

[dependencies]
openjiuwen-core = { path = "../crates/core", default-features = false, features = ["duplex_core", "models-openai"] }
tokio = { version = "1", features = ["macros", "rt"] }
serde_json = "1"
```

## 发起文本请求

将以下代码保存为 `src/main.rs`。在当前终端中通过 `MODEL_BASE`、`MODEL_KEY`、`MODEL_NAME` 提供兼容 OpenAI 的流式服务地址、认证信息和模型名，在示例项目目录运行 `cargo run`。也可以先运行[不依赖网络的会话示例](../../API文档/core/duplexagent/duplexagent.md)。

```rust
use openjiuwen_core::{
    agents::{AgentCard, ReActConfig},
    duplexagent::{react::ReactRuntimeConfig, DuplexReActAgent, StreamFrame},
    session::create_agent_session,
};
use serde_json::json;
use std::{env, error::Error};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut model = ReActConfig::new();
    model.configure_model_client(
        "OpenAI",
        &env::var("MODEL_KEY")?,
        &env::var("MODEL_BASE")?,
        &env::var("MODEL_NAME")?,
        true,
    );
    let config = ReactRuntimeConfig::new(model, "简短回答用户的问题。").with_streaming(true);
    let card = AgentCard::new("local_assistant", "local_assistant", "车控助手");
    let agent = DuplexReActAgent::new(card, config).await?;
    let session = create_agent_session(Some("driver"), Some(agent.card().id()));
    let result: Result<(), Box<dyn Error>> = async {
        let mut stream = agent
            .stream_via_controller(json!({"query": "你好"}), &session, None)
            .await?;
        while let Some(frame) = stream.next_frame().await? {
            match frame {
                StreamFrame::Raw(delta) => println!("{}", serde_json::to_string(&delta)?),
                StreamFrame::Chunk(end) => println!("{}", serde_json::to_string(&end)?),
            }
        }
        Ok(())
    }
    .await;
    agent.release_session("driver").await;
    agent.stop().await;
    result
}
```

`StreamFrame::Raw` 包含增量内容，`StreamFrame::Chunk` 标记终态。已推送的文本不会在终态中重复返回。业务代码还需检查终态是否代表模型或工具失败。只需要完整回答时可以使用 `invoke_controller`。多轮对话中保留智能体并复用会话 ID，等对话真正结束再释放。

## 接入工具和语音

- 通过 `Runner` 以智能体 ID 为标签注册本地工具，再调用 `agent.add_tool_shared(card).await` 声明能力。
- 要管理接管和取消，请通过 `duplexagent::turns` 下的 `DuplexTurnRegistry` 和 `SingleAgentTurnExecutor` 提交轮次，使用返回的轮次 ID 取消。不同会话应使用不同的会话 ID。
- 使用 `duplexagent::voice` 下的 `VoiceTurnRuntime` 和 `VoiceAgentTurnExecutor` 处理 PCM16、ASR 结果和播报。先停止语音会话，再释放共享历史。HTTP 音频客户端需要 `net-http`。

[双工 API 与会话契约](../../API文档/core/duplexagent/duplexagent.md) · [Java 接入](../Java版本/构建duplexAgent.md) · [返回智能体目录](Readme.md)
