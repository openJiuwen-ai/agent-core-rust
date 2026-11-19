# openJiuwen Core（Rust）

[English](README.md) | 简体中文

## 简介

`openjiuwen-core` 是 openJiuwen Core 的 Rust 实现，为大语言模型应用和 Agent 提供高性能、可嵌入的运行时。核心逻辑只实现一次，再通过 PyO3、JNI、NAPI 和 C ABI 暴露给 Python、Java、HarmonyOS 与 C/C++ 应用，让同一套 Agent、工作流和工具能力在不同语言与部署环境中复用。

核心能力包括：

- ReAct Agent、Controller Agent、Duplex Agent、Multi-Agent 与 Workflow 的运行时支持；
- 大语言模型客户端、消息与输出结果处理；
- 工具注册与调用，以及 MCP（Model Context Protocol）客户端；
- A2A（Agent2Agent）客户端、服务端和流式事件处理；
- 会话、上下文、长期记忆、检查点和流式输出；
- 异步执行、并行图执行和分布式 Runner 相关能力；
- 面向 Python、Java、HarmonyOS 和 C/C++ 应用的原生扩展接口。

## 功能特性

### Agent 与流程编排

- `agent_base` 提供所有 Agent 的基础契约；`react_agent` 实现 ReAct 循环并支持持久化运行时；
- `controller_agent` 把任务调度内核适配为 Agent，`duplexagent` 支持双工（实时流式）Agent；
- `multi_agent` 提供多 Agent 协作；`workflow` 提供流程编排，配合图执行内核 `graph` 与原子执行优化 `operator`；
- `controller` 负责任务调度、任务管理与事件队列。

### 模型与工具

- `models`：OpenAI 兼容客户端与多 provider（含 DashScope、自定义端点），支持流式输出与推理亲和性配置；
- `tools`：函数工具、本地工具、MCP 客户端以及 REST/OpenAPI 适配；
- `skills`：`SKILL.md` 技能注册表、frontmatter 解析与远程技能拉取；
- `store`：KV、DB、Message、Vector、MemoryIndex、Embedding、Reranker 七类存储面，内置内存与 SQLite 实现，可扩展 Redis 等后端；
- `sys_operation`：系统操作卡片及本地执行运行时。

### 会话、上下文与记忆

- `session` 管理消息历史、会话状态与检查点；`context` 负责上下文组装、压缩与流式输出；
- `memory` 提供长期记忆的抽取、存储与检索管线，存储接口统一走 `store`。

### 协议与分布式运行

- `a2a/client` 与 `a2a/server` 提供 A2A 客户端、服务端、事件转换和流式映射；
- `runner` 提供运行入口、远程客户端、消息队列与分布式执行接口；
- `remote_agent_access` 是 Agent 远程访问 A2A 的下沉接口面。

### 多语言绑定与插件

- `openjiuwen-py`：PyO3 扩展，生成 `openjiuwenrust` Python 包；
- `openjiuwen-jni`：JNI 绑定，打包 `com.openjiuwen` Java API 与原生库；`openjiuwen-memory-jni` 单独提供长期记忆 AAR；
- `openjiuwen-napi`：HarmonyOS/ArkTS 原生模块；
- `openjiuwen-capi`：稳定的 C ABI 与 C++ 绑定；
- `openjiuwen-gateway`：宿主侧 Channel 与 Cron 适配器（不含 Agent 运行时），`openjiuwen-gateway-capi` 对外暴露微信 Channel；
- `plugin`：宿主侧动态库插件管理与插件 ABI，`plugins/` 下提供 context、tool search、memory 三类插件示例。

### 构建裁剪与可观测性

- 预设档位 `l0` / `l1` / `l2` / `full`，可按设备能力裁剪依赖与体积；
- 日志编译级别可裁剪：`max_level_off`、`max_level_error`、`max_level_warn`、`max_level_info`、`max_level_debug`、`max_level_trace`。

## 架构简介

`crates/core` 按六层组织，依赖只允许从高层指向低层；同层模块默认互不依赖，例外边在架构文档中逐条登记并由门禁校验。

| 层 | 模块 | 职责 |
| --- | --- | --- |
| 5 | `a2a/server`、`runner` | 入口与协议端点 |
| 4 | `agent_base`、`react_agent`、`controller_agent`、`duplexagent`、`multi_agent`、`workflow` | Agent 与流程编排 |
| 3 | `controller`、`graph`、`operator` | 编排控制与执行内核 |
| 2 | `session`、`context`、`memory` | 会话与领域状态 |
| 1 | `tools`、`models`、`store`、`sys_operation`、`plugin`、`skills` | 基础设施与领域数据 |
| 0 | `common` | 基础原语 |

工作区按职责拆分为 `crates/core`（核心库）、`crates/gateway`（宿主侧通道与定时适配）、`crates/harness`（开发与测试宿主）、`crates/ffi/*`（各语言绑定）和 `plugins/*`（外部插件）。Core 的 feature 档位决定编入的能力：

| 档位 | 编入能力 |
| --- | --- |
| `l0` | OpenAI 兼容模型客户端、本地工具、内存存储、会话/上下文、ReAct Agent、Runner |
| `l1` | `l0` + DashScope/推理亲和/自定义模型、MCP 与 REST 工具、SQLite/Redis/网络存储、长期记忆、A2A 客户端 |
| `l2` | 等同于 `full` |
| `full` | 全量：Workflow、Duplex/Multi-Agent、技能、插件、A2A 服务端等 |

分层约束与依赖规则的唯一权威说明见 [架构约束](docs/architecture/ARCHITECTURE.zh.md)；feature 拓扑与裁剪方式见 [Rust 编译特性与功能裁剪](docs/architecture/rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)（[English](docs/architecture/rust编译特性与功能裁剪/en/Rust编译特性与功能裁剪.md)）。

## 仓库结构

```text
.
├── Cargo.toml
├── crates/
│   ├── core/                  # openjiuwen-core：Agent、工作流、模型与工具核心库
│   ├── gateway/               # openjiuwen-gateway：宿主侧 Channel 与 Cron 适配器（不含 Agent 运行时）
│   ├── harness/               # openjiuwen-harness：开发、测试与 coding runtime 宿主
│   └── ffi/                   # 语言与平台绑定
│       ├── capi/              # openjiuwen-capi：C ABI 与 C++ 绑定
│       ├── gateway_capi/      # openjiuwen-gateway-capi：gateway 微信 Channel 的 C ABI
│       ├── jni/               # openjiuwen-jni：Java/JNI 绑定
│       ├── jni-memory/        # openjiuwen-memory-jni：长期记忆专属 JNI 桥
│       ├── napi/              # openjiuwen-napi：HarmonyOS/ArkTS 原生模块
│       └── py/                # openjiuwen-py：Python/PyO3 扩展
├── plugins/                   # 外部插件示例：context、tool_search、memory（cdylib）
├── tests/e2e/                 # openjiuwen-tests：跨语言迁移测试
├── docs/                      # 架构、API 与使用文档
├── scripts/ci/                # feature、体积、L0 与 NAPI 等门禁脚本
└── build.sh                   # Python 扩展、JNI 库与 Java 包装包构建脚本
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
cd jiuwen-core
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

## 样例 1：Rust 原生构建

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

## 样例 2：FFI（Java）接口构建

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

| 模块 | 说明 |
| --- | --- |
| `common` | 基础原语，不依赖同仓其他模块 |
| `tools` / `models` / `store` | 工具接口与 schema、模型接口与数据、七类存储面及默认实现 |
| `skills` / `sys_operation` / `plugin` | 技能注册表、系统操作卡片、动态库插件 ABI |
| `session` / `context` / `memory` | 会话与检查点、上下文引擎、长期记忆引擎 |
| `controller` / `graph` / `operator` | 任务调度、图执行内核、原子执行与优化 |
| `agent_base` 及 `react_agent` / `controller_agent` / `duplexagent` / `multi_agent` | Agent 基础契约与各形态实现 |
| `workflow` | 流程编排，组件可复用 Agent 与模型能力 |
| `a2a` / `runner` | A2A 协议端点与运行入口、分布式执行 |

各语言绑定见上文“功能特性 → 多语言绑定与插件”。

## 测试与检查

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo test -p openjiuwen-core
cargo test --workspace
```

`crates/core/tests/arch_*.rs` 会校验分层依赖方向；`scripts/ci` 提供 feature、体积、L0 与 NAPI 等门禁脚本。Java 包测试（默认排除需要外部服务和原生运行环境的 spike 测试）：

```bash
cd crates/ffi/jni
mvn test
```

## 参与贡献

欢迎通过以下方式参与：

- 提交 Issue 和功能建议；
- 改进文档和示例；
- 提交修复和测试；
- 分享 Agent、MCP 或 A2A 集成经验。

提交代码前请：

1. 阅读仓库根目录 [AGENTS.md](AGENTS.md) 与 [架构约束](docs/architecture/ARCHITECTURE.zh.md)，涉及 `crates/core/src` 的改动必须遵守分层与依赖规则；
2. 运行 `cargo fmt --all -- --check`、`cargo check --workspace` 和受影响模块的测试；
3. 涉及 feature 名称、默认 feature 或档位语义时，同步中英文文档与 `scripts/ci` 相关检查。

## 开源许可证

本项目采用 Apache License 2.0 发布（许可证声明与 workspace `Cargo.toml` 一致），全文见 [LICENSE](LICENSE)；随附的三方开源软件版权与许可证声明见 [Open_Source_Software_Notice.txt](Open_Source_Software_Notice.txt)。

本项目提供 Agent 和工作流编排能力，不内置任何具体 AI 模型。将模型接入具体业务场景时，使用者应自行承担数据安全、内容安全、许可及适用法律法规（包括欧盟《人工智能法案》）要求下的合规责任。
