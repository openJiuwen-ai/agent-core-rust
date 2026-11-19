# openJiuwen Core (Rust)

English | [简体中文](README.zh.md)

## Overview

`openjiuwen-core` is the Rust implementation of openJiuwen Core, providing a high-performance, embeddable runtime for large language model applications and agents. The core is implemented once and exposed to Python, Java, HarmonyOS, and C/C++ through PyO3, JNI, NAPI, and a C ABI, so the same agent, workflow, and tool capabilities are reused across languages and deployment environments.

Core capabilities:

- Runtime support for ReAct Agents, Controller Agents, Duplex Agents, Multi-Agent collaboration, and Workflows;
- LLM clients, message handling, and output processing;
- Tool registration and invocation, plus an MCP (Model Context Protocol) client;
- A2A (Agent2Agent) client, server, and streaming event handling;
- Sessions, context, long-term memory, checkpoints, and streaming output;
- Asynchronous execution, parallel graph execution, and distributed Runner capabilities;
- Native extension interfaces for Python, Java, HarmonyOS, and C/C++ applications.

## Features

### Agents and orchestration

- `agent_base` defines the base contract shared by all agents; `react_agent` implements the ReAct loop with a persistable runtime;
- `controller_agent` adapts the task-scheduling kernel into an agent, and `duplexagent` provides real-time streaming (duplex) agents;
- `multi_agent` covers multi-agent collaboration; `workflow` provides process orchestration on top of the graph engine `graph` and atomic execution/optimization in `operator`;
- `controller` handles task scheduling, task management, and event queues.

### Models and tools

- `models`: OpenAI-compatible clients and multiple providers (including DashScope and custom endpoints), with streaming output and inference-affinity configuration;
- `tools`: function tools, local tools, an MCP client, and REST/OpenAPI adapters;
- `skills`: a `SKILL.md` skill registry, frontmatter parsing, and remote skill fetching;
- `store`: seven storage surfaces (KV, DB, Message, Vector, MemoryIndex, Embedding, Reranker) with built-in in-memory and SQLite implementations, extensible to Redis and other backends;
- `sys_operation`: system operation cards and their local execution runtime.

### Sessions, context, and memory

- `session` manages message history, session state, and checkpoints; `context` handles context assembly, compression, and streaming output;
- `memory` provides the long-term memory extraction, storage, and retrieval pipeline, using `store` for persistence.

### Protocols and distributed execution

- `a2a/client` and `a2a/server` provide the A2A client, server, event conversion, and streaming mapping;
- `runner` provides the execution entry point, remote clients, message queues, and distributed execution interfaces;
- `remote_agent_access` is the lower-level interface for agents to reach A2A remotely.

### Multi-language bindings and plugins

- `openjiuwen-py`: a PyO3 extension that builds the `openjiuwenrust` Python package;
- `openjiuwen-jni`: JNI bindings that package the `com.openjiuwen` Java API and native library; `openjiuwen-memory-jni` ships a separate long-term-memory AAR;
- `openjiuwen-napi`: a HarmonyOS/ArkTS native module;
- `openjiuwen-capi`: a stable C ABI with C++ bindings;
- `openjiuwen-gateway`: host-owned Channel and Cron adapters (no agent runtime), with `openjiuwen-gateway-capi` exposing the WeChat channel;
- `plugin`: host-side dynamic library plugin management and plugin ABI, with context, tool-search, and memory plugin samples under `plugins/`.

### Build trimming and observability

- Preset profiles `l0` / `l1` / `l2` / `full` let you trim dependencies and binary size per device capability;
- Logging compile levels can be trimmed: `max_level_off`, `max_level_error`, `max_level_warn`, `max_level_info`, `max_level_debug`, and `max_level_trace`.

## Architecture

`crates/core` is organized into six layers. Dependencies may only point from higher layers to lower ones; modules in the same layer do not depend on each other by default, and the few approved exception edges are registered and enforced by architecture gates.

| Layer | Modules | Responsibility |
| --- | --- | --- |
| 5 | `a2a/server`, `runner` | Entry points and protocol endpoints |
| 4 | `agent_base`, `react_agent`, `controller_agent`, `duplexagent`, `multi_agent`, `workflow` | Agents and process orchestration |
| 3 | `controller`, `graph`, `operator` | Orchestration control and execution kernel |
| 2 | `session`, `context`, `memory` | Sessions and domain state |
| 1 | `tools`, `models`, `store`, `sys_operation`, `plugin`, `skills` | Infrastructure and domain data |
| 0 | `common` | Base primitives |

The workspace splits responsibilities across `crates/core` (core library), `crates/gateway` (host-side channel and cron adapters), `crates/harness` (development and test host), `crates/ffi/*` (language bindings), and `plugins/*` (external plugins). Core feature profiles determine which capabilities are compiled in:

| Profile | Included capabilities |
| --- | --- |
| `l0` | OpenAI-compatible model client, local tools, in-memory store, session/context, ReAct agent, Runner |
| `l1` | `l0` + DashScope/inference-affinity/custom models, MCP and REST tools, SQLite/Redis/network stores, long-term memory, A2A client |
| `l2` | Same as `full` |
| `full` | Everything: workflows, duplex/multi-agent, skills, plugins, A2A server, and more |

The authoritative description of layering and dependency rules is [ARCHITECTURE.zh.md](docs/architecture/ARCHITECTURE.zh.md) (Chinese); feature topology and trimming are described in [Rust build features and trimming](docs/architecture/rust编译特性与功能裁剪/en/Rust编译特性与功能裁剪.md) ([中文](docs/architecture/rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)).

## Repository layout

```text
.
├── Cargo.toml
├── crates/
│   ├── core/                  # openjiuwen-core: agents, workflows, models, and tools
│   ├── gateway/               # openjiuwen-gateway: host-side Channel and Cron adapters (no agent runtime)
│   ├── harness/               # openjiuwen-harness: development, test, and coding runtime host
│   └── ffi/                   # Language and platform bindings
│       ├── capi/              # openjiuwen-capi: C ABI and C++ bindings
│       ├── gateway_capi/      # openjiuwen-gateway-capi: C ABI for the gateway WeChat channel
│       ├── jni/               # openjiuwen-jni: Java/JNI bindings
│       ├── jni-memory/        # openjiuwen-memory-jni: long-term-memory-only JNI bridge
│       ├── napi/              # openjiuwen-napi: HarmonyOS/ArkTS native module
│       └── py/                # openjiuwen-py: Python/PyO3 extension
├── plugins/                   # External plugin samples: context, tool_search, memory (cdylib)
├── tests/e2e/                 # openjiuwen-tests: cross-language migration tests
├── docs/                      # Architecture, API, and usage documentation
├── scripts/ci/                # Feature, size, L0, and NAPI gate scripts
└── build.sh                   # Build script for the Python extension, JNI library, and Java wrapper package
```

## Quick start

### Requirements

- Rust 1.86 or later;
- Python 3.10 or later (for building the Python extension);
- `maturin >= 1.0` (for building the Python extension);
- JDK 21 and Maven (for building the Java/JNI package);
- HarmonyOS, Linux, macOS, or Windows. `build.sh` requires Bash; on Windows you can run the equivalent Cargo, Maturin, and Maven commands directly.

### Build the Rust core

```bash
git clone <repository-url>
cd jiuwen-core
cargo check --workspace
cargo build --workspace
```

Build only the core library:

```bash
cargo build -p openjiuwen-core
```

### Build the Python extension

Install `maturin` in an activated Python virtual environment, then run:

```bash
cd crates/ffi/py
maturin develop --release
```

After installation, the `openjiuwenrust` package is available. It mirrors the common import paths of the openJiuwen Python API, backed by the Rust `_rust` extension module.

### Build the Java/JNI bindings

Build the JNI native library and the Java wrapper package:

```bash
cargo build -p openjiuwen-jni
cd crates/ffi/jni
mvn -DskipTests package
```

You can also use the repository script to build the Python extension, JNI library, and Java wrapper package end to end:

```bash
./build.sh                 # Compile check, then produce JNI/Java build artifacts
./build.sh --install       # Also install the Python extension and Maven package
./build.sh --clean --install
```

`--install` installs the PyO3 extension into the current Python environment and the Java package into the local Maven repository. Make sure `maturin` and `mvn` are available in your environment before running the script.

## Example 1: Native Rust build

Let's create a simple `ReActAgent` that calls an LLM to generate a piece of text:

```rust
use std::env;

use openjiuwen_core::agents::{AgentCard, ReActAgent, ReActAgentConfig};
use openjiuwen_core::runner::{AgentRef, Runner};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Provide the LLM configuration through environment variables
    let provider = env::var("MODEL_PROVIDER").unwrap_or_else(|_| "OpenAI".to_string());
    let api_key = env::var("API_KEY").expect("Please set API_KEY");
    let api_base = env::var("API_BASE").expect("Please set API_BASE");
    let model_name = env::var("MODEL_NAME").expect("Please set MODEL_NAME");

    // Create the ReActAgent configuration
    let mut config = ReActAgentConfig::new();
    config
        .configure_model_client(&provider, &api_key, &api_base, &model_name, true)
        .configure_max_iterations(5)
        .configure_prompt_template(vec![json!({
            "role": "system",
            "content": "You are a concise AI assistant. Answer the user's question directly."
        })]);

    // Create and configure the ReActAgent
    let card = AgentCard::new(
        "hello_react_agent",
        "Hello ReAct Agent",
        "Generate text with a large language model",
    );
    let mut agent = ReActAgent::new(card);
    agent.configure(config);

    // Run the agent
    let result = Runner::run_agent(
        AgentRef::Instance(Box::new(agent)),
        json!({"query": "Tell me a joke in 20 characters or fewer"}),
        None,
    )
    .await;

    if let Some(value) = result.get_value() {
        let output = value
            .get("output")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        println!("ReActAgent output >>> {output}");
        Ok(())
    } else {
        let error = result.get_error().expect("Runner returned an empty result");
        Err(std::io::Error::new(std::io::ErrorKind::Other, error.to_string()).into())
    }
}
```

Set the model configuration before running. For example, on Linux or macOS:

```bash
export MODEL_PROVIDER=OpenAI
export API_BASE=https://api.openai.com/v1
export API_KEY=your_api_key
export MODEL_NAME=gpt-4o-mini
```

On Windows PowerShell:

```powershell
$env:MODEL_PROVIDER = "OpenAI"
$env:API_BASE = "https://api.openai.com/v1"
$env:API_KEY = "your_api_key"
$env:MODEL_NAME = "gpt-4o-mini"
```

Save the code as `crates/core/examples/react_agent.rs`, then run:

```bash
cargo run -p openjiuwen-core --example react_agent
```

Expected output:

```text
ReActAgent output >>> The output depends on the model you configure.
```

## Example 2: FFI (Java) build

The following creates the same `ReActAgent` through the Java API. The Java object invokes the Rust agent runtime through JNI/FFI; the model configuration, system prompt, user question, and output handling match Example 1.

First build the JNI native library and install the Java package into the local Maven repository:

```bash
./build.sh --install
```

Add the dependency to your Java project's `pom.xml`:

```xml
<dependency>
    <groupId>com.openjiuwen</groupId>
    <artifactId>agent-core-rust</artifactId>
    <version>0.1.12</version>
</dependency>
```

Create `ReActAgentFfiDemo.java`:

```java
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.List;
import java.util.Map;

public class ReActAgentFfiDemo {
    public static void main(String[] args) {
        // Provide the LLM configuration through environment variables
        String provider = envOrDefault("MODEL_PROVIDER", "OpenAI");
        String apiKey = requireEnv("API_KEY");
        String apiBase = requireEnv("API_BASE");
        String modelName = requireEnv("MODEL_NAME");

        // Create the ReActAgent configuration
        ReActAgentConfig config = new ReActAgentConfig()
                .configureModelClient(provider, apiKey, apiBase, modelName, true)
                .configureMaxIterations(5)
                .configurePromptTemplate(List.of(Map.of(
                        "role", "system",
                        "content", "You are a concise AI assistant. Answer the user's question directly."
                )));

        // Create and configure the ReActAgent; JniReActAgent drives the Rust core underneath
        AgentCard card = AgentCard.builder()
                .id("hello_react_agent")
                .name("Hello ReAct Agent")
                .description("Generate text with a large language model")
                .build();
        ReActAgent agent = new ReActAgent(card);
        agent.configure(config);

        try {
            // Run the agent
            Object result = Runner.runAgent(
                    agent,
                    Map.of("query", "Tell me a joke in 20 characters or fewer"),
                    null,
                    null
            );

            if (!(result instanceof Map<?, ?> resultMap)) {
                throw new IllegalStateException("Runner returned an invalid result: " + result);
            }

            Object output = resultMap.get("output");
            System.out.println("ReActAgent output >>> "
                    + (output == null ? "" : output));
        } finally {
            agent.destroy();
        }
    }

    private static String requireEnv(String name) {
        String value = System.getenv(name);
        if (value == null || value.isBlank()) {
            throw new IllegalStateException("Please set the environment variable " + name);
        }
        return value;
    }

    private static String envOrDefault(String name, String defaultValue) {
        String value = System.getenv(name);
        return value == null || value.isBlank() ? defaultValue : value;
    }
}
```

Set the environment variables as in Example 1. Compile and run with Maven:

```bash
mvn compile exec:java -Dexec.mainClass=ReActAgentFfiDemo
```

Expected output:

```text
ReActAgent output >>> The output depends on the model you configure.
```

## Modules

| Module | Description |
| --- | --- |
| `common` | Base primitives with no in-repo dependencies |
| `tools` / `models` / `store` | Tool interfaces and schema, model interfaces and data, seven storage surfaces with default implementations |
| `skills` / `sys_operation` / `plugin` | Skill registry, system operation cards, dynamic library plugin ABI |
| `session` / `context` / `memory` | Sessions and checkpoints, context engine, long-term memory engine |
| `controller` / `graph` / `operator` | Task scheduling, graph execution kernel, atomic execution and optimization |
| `agent_base` with `react_agent` / `controller_agent` / `duplexagent` / `multi_agent` | Base agent contract and concrete agent forms |
| `workflow` | Process orchestration whose components reuse agents and model capabilities |
| `a2a` / `runner` | A2A protocol endpoints plus the execution entry point and distributed execution |

Language bindings are described in "Features → Multi-language bindings and plugins" above.

## Tests and checks

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo test -p openjiuwen-core
cargo test --workspace
```

`crates/core/tests/arch_*.rs` enforces the layer dependency directions; `scripts/ci` provides feature, size, L0, and NAPI gate scripts. Java package tests (spike tests that need external services or a native runtime environment are excluded by default):

```bash
cd crates/ffi/jni
mvn test
```

## Contributing

Contributions are welcome:

- File issues and feature requests;
- Improve documentation and examples;
- Submit fixes and tests;
- Share your experience integrating agents, MCP, or A2A.

Before submitting code:

1. Read [AGENTS.md](AGENTS.md) and [ARCHITECTURE.zh.md](docs/architecture/ARCHITECTURE.zh.md) (Chinese); changes under `crates/core/src` must follow the layering and dependency rules;
2. Run `cargo fmt --all -- --check`, `cargo check --workspace`, and the tests for the modules you touched;
3. When feature names, default features, or profile semantics change, update both the Chinese and English documentation and the related `scripts/ci` checks.

## License

This project is released under the Apache License 2.0 (matching the workspace `Cargo.toml`); see [LICENSE](LICENSE) for the full text. The accompanying third-party open source copyright and license notices are in [Open_Source_Software_Notice.txt](Open_Source_Software_Notice.txt).

This project provides agent and workflow orchestration capabilities and bundles no specific AI model. When integrating models into a concrete business scenario, users are responsible for data security, content safety, licensing, and compliance with applicable laws and regulations (including the EU AI Act).
