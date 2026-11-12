# openJiuwen Core（Rust）

中文版

## 简介

`openjiuwen-rust` 是 openJiuwen Core 的 Rust 实现，为大语言模型应用和 Agent 提供高性能、可嵌入的运行时。项目以 Rust 核心能力为基础，同时提供 Python（PyO3）和 Java（JNI）绑定，方便在不同语言和部署环境中复用同一套 Agent、工作流和工具能力。

核心能力包括：

- ReAct Agent、Workflow 和 Duplex Agent 的运行时支持；
- 大语言模型客户端、消息与输出结果处理；
- 工具注册与调用，以及 MCP（Model Context Protocol）客户端；
- A2A（Agent2Agent）客户端、服务端和流式事件处理；
- 会话、上下文、检查点和流式输出；
- 感知触发引擎（awareness，结构化条件 ECA）；
- 异步执行、并行图执行和分布式 Runner 相关能力；
- 面向 Python 和 Java 应用的原生扩展接口。

## 为什么选择 Rust 核心

- **高性能异步运行时**：基于 Tokio 和 Rust async，适合高并发 I/O、流式响应和长生命周期 Agent。
- **跨语言复用**：核心逻辑只实现一次，通过 PyO3 和 JNI 暴露给 Python、Java 应用。
- **协议能力完整**：内置 MCP 和 A2A 集成，可连接远程工具、Agent 服务和流式任务。
- **可嵌入、可扩展**：核心 crate 可以直接作为 Rust 依赖，也可以编译为 Python 扩展或 Java 原生库。
- **可控的日志与构建特性**：支持 `max_level_off`、`max_level_error`、`max_level_warn`、`max_level_info`、`max_level_debug` 和 `max_level_trace` 编译特性。

## 仓库结构

```text
.
├── Cargo.toml
├── crates/
│   ├── core/                  # Rust 核心库（Cargo 包名 openjiuwen-core）
│   ├── harness/               # 开发与测试宿主（Cargo 包名 openjiuwen-harness）
│   └── ffi/                   # 语言和平台绑定（FFI 层）
│       ├── capi/              # C ABI（Cargo 包名 openjiuwen-capi）
│       ├── jni/               # Java/JNI（Cargo 包名 openjiuwen-jni）
│       ├── napi/              # HarmonyOS NAPI（Cargo 包名 openjiuwen-napi）
│       └── py/                # Python/PyO3（Cargo 包名 openjiuwen-py）
├── docs/                      # 设计、数据结构和集成文档
└── build.sh                   # Python 扩展、JNI 库和 Java 包装包构建脚本
```

## 快速开始

### 环境要求

- Rust 1.86 或更高版本；
- Python 3.10 或更高版本（构建 Python 扩展时使用）；
- `maturin >= 1.0`（构建 Python 扩展）；
- JDK 21 和 Maven（构建 Java/JNI 包）；
- HarmonyOS、Linux、macOS 或 Windows。`build.sh` 使用 Bash；Windows 用户可以直接使用 Cargo、Maturin 和 Maven 的等价命令。

### 编译 Rust 核心

```bash
git clone <repository-url>
cd jiuwen-rust
cargo check --workspace
cargo build --workspace
```

只构建核心库：

```bash
cargo build -p openjiuwen-core
```

### 构建 Python 扩展

在已激活的 Python 虚拟环境中安装 `maturin`，然后执行：

```bash
cd crates/ffi/py
maturin develop --release
```

安装后可以使用 `openjiuwenrust` 包。该包镜像 openJiuwen Python API 的常用导入路径，底层实现来自 Rust `_rust` 扩展模块。

### 构建 Java/JNI 绑定

构建 JNI 原生库和 Java 包装包：

```bash
cargo build -p openjiuwen-jni
cd crates/ffi/jni
mvn -DskipTests package
```

也可以使用仓库脚本完成 Python 扩展、JNI 库和 Java 包装包的完整构建：

```bash
./build.sh                 # 编译检查，并生成 JNI/Java 构建产物
./build.sh --install       # 同时安装 Python 扩展和 Maven 包
./build.sh --clean --install
```

`--install` 会将 PyO3 扩展安装到当前 Python 环境，并将 Java 包安装到本地 Maven 仓库。执行脚本前，请确保当前环境中存在 `maturin` 和 `mvn`。

## 样例1：Rust原生构建

让我们创建一个简单的 `ReActAgent`，调用大语言模型生成一段文本：

```rust
use std::env;

use openjiuwen_core::agents::{AgentCard, ReActAgent, ReActAgentConfig};
use openjiuwen_core::runner::{AgentRef, Runner};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 请通过环境变量提供大语言模型配置信息
    let provider = env::var("MODEL_PROVIDER").unwrap_or_else(|_| "OpenAI".to_string());
    let api_key = env::var("API_KEY").expect("请设置 API_KEY");
    let api_base = env::var("API_BASE").expect("请设置 API_BASE");
    let model_name = env::var("MODEL_NAME").expect("请设置 MODEL_NAME");

    // 创建 ReActAgent 配置
    let mut config = ReActAgentConfig::new();
    config
        .configure_model_client(&provider, &api_key, &api_base, &model_name, true)
        .configure_max_iterations(5)
        .configure_prompt_template(vec![json!({
            "role": "system",
            "content": "你是一名简洁的 AI 助手。请直接回答用户问题。"
        })]);

    // 创建并配置 ReActAgent
    let card = AgentCard::new(
        "hello_react_agent",
        "Hello ReAct Agent",
        "使用大语言模型生成文本",
    );
    let mut agent = ReActAgent::new(card);
    agent.configure(config);

    // 运行 Agent
    let result = Runner::run_agent(
        AgentRef::Instance(Box::new(agent)),
        json!({"query": "请讲一个不超过 20 个字的笑话"}),
        None,
    )
    .await;

    if let Some(value) = result.get_value() {
        let output = value
            .get("output")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        println!("ReActAgent 输出结果 >>> {output}");
        Ok(())
    } else {
        let error = result.get_error().expect("Runner 返回了空结果");
        Err(std::io::Error::new(std::io::ErrorKind::Other, error.to_string()).into())
    }
}
```

运行前设置模型配置。例如在 Linux 或 macOS 中：

```bash
export MODEL_PROVIDER=OpenAI
export API_BASE=https://api.openai.com/v1
export API_KEY=your_api_key
export MODEL_NAME=gpt-4o-mini
```

在 Windows PowerShell 中：

```powershell
$env:MODEL_PROVIDER = "OpenAI"
$env:API_BASE = "https://api.openai.com/v1"
$env:API_KEY = "your_api_key"
$env:MODEL_NAME = "gpt-4o-mini"
```

将代码保存到 `crates/core/examples/react_agent.rs` 后运行：

```bash
cargo run -p openjiuwen-core --example react_agent
```

预期输出：

```text
ReActAgent 输出结果 >>> 冰箱辞职了，因为它心太冷。
```

## 样例2：FFI(Java)接口构建

下面使用 Java API 创建相同的 `ReActAgent`。Java 对象会通过 JNI/FFI 调用 Rust 实现的 Agent 运行时，模型配置、系统提示词、用户问题和输出逻辑均与样例 1 一致。

首先构建 JNI 原生库，并将 Java 包安装到本地 Maven 仓库：

```bash
./build.sh --install
```

在 Java 项目的 `pom.xml` 中添加依赖：

```xml
<dependency>
    <groupId>com.openjiuwen</groupId>
    <artifactId>agent-core-rust</artifactId>
    <version>0.1.12</version>
</dependency>
```

创建 `ReActAgentFfiDemo.java`：

```java
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.List;
import java.util.Map;

public class ReActAgentFfiDemo {
    public static void main(String[] args) {
        // 请通过环境变量提供大语言模型配置信息
        String provider = envOrDefault("MODEL_PROVIDER", "OpenAI");
        String apiKey = requireEnv("API_KEY");
        String apiBase = requireEnv("API_BASE");
        String modelName = requireEnv("MODEL_NAME");

        // 创建 ReActAgent 配置
        ReActAgentConfig config = new ReActAgentConfig()
                .configureModelClient(provider, apiKey, apiBase, modelName, true)
                .configureMaxIterations(5)
                .configurePromptTemplate(List.of(Map.of(
                        "role", "system",
                        "content", "你是一名简洁的 AI 助手。请直接回答用户问题。"
                )));

        // 创建并配置 ReActAgent；底层由 JniReActAgent 调用 Rust 核心
        AgentCard card = AgentCard.builder()
                .id("hello_react_agent")
                .name("Hello ReAct Agent")
                .description("使用大语言模型生成文本")
                .build();
        ReActAgent agent = new ReActAgent(card);
        agent.configure(config);

        try {
            // 运行 Agent
            Object result = Runner.runAgent(
                    agent,
                    Map.of("query", "请讲一个不超过 20 个字的笑话"),
                    null,
                    null
            );

            if (!(result instanceof Map<?, ?> resultMap)) {
                throw new IllegalStateException("Runner 返回了无效结果: " + result);
            }

            Object output = resultMap.get("output");
            System.out.println("ReActAgent 输出结果 >>> "
                    + (output == null ? "" : output));
        } finally {
            agent.destroy();
        }
    }

    private static String requireEnv(String name) {
        String value = System.getenv(name);
        if (value == null || value.isBlank()) {
            throw new IllegalStateException("请设置环境变量 " + name);
        }
        return value;
    }

    private static String envOrDefault(String name, String defaultValue) {
        String value = System.getenv(name);
        return value == null || value.isBlank() ? defaultValue : value;
    }
}
```

环境变量设置方式与样例 1 相同。使用 Maven 编译并运行：

```bash
mvn compile exec:java -Dexec.mainClass=ReActAgentFfiDemo
```

预期输出：

```text
ReActAgent 输出结果 >>> 冰箱辞职了，因为它心太冷。
```

## 主要模块

### Agent 与工作流

`openjiuwen-core` 提供单 Agent、ReAct、Workflow、Duplex Agent 和任务调度能力，可组合模型调用、工具调用、上下文管理和回调处理。

### 模型与工具

`foundation::llm` 提供模型客户端和请求配置，支持 OpenAI 兼容接口及多个 provider。`foundation::tool` 提供函数工具、MCP、REST/OpenAPI 等工具适配能力。

### 会话、上下文与持久化

`session` 和 `context` 负责消息历史、流式输出、上下文压缩、检查点和恢复。持久化后端包含内存和 SQLite 实现，并提供 Redis 等扩展能力。

### 感知触发引擎

`awareness` 提供结构化条件的感知触发（ECA）运行时：information 中心端口承载事件/信号查询与订阅，trigger 侧涵盖条件/动作模型、复合求值与定义校验、SQLite 持久化（schema 迁移 + 运行时锁）、时间/信号/事件源，以及 claim/dispatch/retry/recover 的触发执行。通过 `awareness-core` / `awareness-sqlite` feature 裁剪。

### A2A 与分布式运行

`extension::a2a` 提供 A2A 客户端、服务端、事件转换和流式映射；`runner` 提供 Runner、远程客户端、消息队列和分布式执行相关接口。

### Python 与 Java 绑定

- `openjiuwen-py`：通过 PyO3 生成 `openjiuwenrust` Python 扩展，供 Python Agent 使用。多 Agent 示例 `demo_py` 已迁出本仓库，单独维护；
- `openjiuwen-jni`：通过 JNI 暴露 Rust 核心，并打包 `com.openjiuwen` Java API 和原生库。

## 测试与检查

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo test -p openjiuwen-core
cargo test --workspace
```

Java 包测试（默认排除需要外部服务和原生运行环境的 spike 测试）：

```bash
cd crates/ffi/jni
mvn test
```

## 日志与配置

Rust 日志默认使用 `debug` 编译级别，可通过 `RUST_LOG` 调整运行时级别：

```bash
RUST_LOG=info cargo run -p openjiuwen-core --example a2a_echo_server
```

生产构建可以选择更严格的编译级别，例如：

```bash
cargo build --workspace --no-default-features --features max_level_info --release
```

模型配置通常包含 provider、API 地址、API key、模型名、超时、重试次数和 TLS 校验选项。请勿将真实密钥提交到仓库；推荐使用环境变量或本地配置文件注入。

## 贡献

欢迎通过以下方式参与：

- 提交 Issue 和功能建议；
- 改进文档和示例；
- 提交修复和测试；
- 分享 Agent、MCP 或 A2A 集成经验。

提交代码前，请至少运行 `cargo fmt --all -- --check`、`cargo check --workspace` 和受影响模块的测试。

## 许可证

本项目采用 MIT License 发布（许可证声明与 workspace `Cargo.toml` 一致）。

本项目提供 Agent 和工作流编排能力，不内置任何具体 AI 模型。将模型接入具体业务场景时，使用者应自行承担数据安全、内容安全、许可及适用法律法规（包括欧盟《人工智能法案》）要求下的合规责任。
