# core Rust 模块 API

本文档按 `openjiuwen-core` 的公开顶层模块拆分，参考了 `openjiuwen/agent-core` 的包级 README 与模块文件组织方式。接口名称、可见性和 feature 条件以当前仓库 `crates/core/src/lib.rs` 及各模块门面为准；内部 `pub(crate)` 路径不作为外部 Rust 应用的稳定入口。

文档沿用 Python API 的组织形式：`core.README.md` 是核心包总览；`core/<模块>.README.md` 是模块总览，与同名目录并列；具体类型、trait 和方法放在 `core/<模块>/` 内的接口页。接口较多时，继续采用“子模块总览 + 同名目录”的结构。模块总览只介绍职责、feature 和接口导航；具体接口页说明公开路径、签名、参数、返回值、错误和样例。

模块目录使用当前 Rust 公开名称，如 `agents`、`context`、`models`。`core` 是文档分组名称，Rust 导入路径仍为 `openjiuwen_core::...`。例如 `models/prompt/` 和 `workflow/components/` 是文档主题分组，其中的类型通过 `models`、`workflow` 根门面导入，具体路径以各接口页为准。

```text
API文档/
├── core.README.md
└── core/
    ├── runner.README.md
    ├── runner/
    │   ├── runner.md
    │   └── resource_manager/resource_manager.md
    ├── context.README.md
    └── context/
        ├── config.md
        ├── context_engine.md
        ├── base.md
        ├── processors.README.md
        └── processors/base.md
```

## 使用前提

```toml
[dependencies]
openjiuwen-core = { version = "0.1", default-features = false, features = ["full", "max_level_off"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
serde_json = "1"
```

设备或精简构建应按实际能力选择 `l0`、`l1`、`l2`，不要为了获得某一个类型直接启用全部 feature。在仓库根目录使用 PowerShell 或 Bash（Rust 1.86+）确认当前 feature 的公开面：

```text
cargo doc --locked -p openjiuwen-core --no-deps --no-default-features --features full,max_level_off
cargo tree --locked -p openjiuwen-core -e features
```

## 模块导航

| 模块 | 作用 | feature / 入口 |
| --- | --- | --- |
| [`a2a`](core/a2a.README.md) | Agent2Agent 客户端、服务端和协议转换 | `a2a` 始终存在；wire client 需 `a2a_client`，server 需 `a2a_server` |
| [`agents`](core/agents.README.md) | Agent、ReAct、能力、Rail、注册表和运行时门面 | 共享契约、配置和 skills 始终存在；实现、runtime、注册表条目及记忆 Rail 见模块 feature 表 |
| [`common`](core/common.README.md) | 异常、日志、Schema 和运行配置 | 始终存在 |
| [`context`](core/context.README.md) | 上下文引擎、窗口、处理器和 Token 计数 | 始终存在 |
| [`controller`](core/controller.README.md) | 任务、事件、执行器和调度器 | 共享数据与配置常驻；执行、调度、任务管理和事件队列需要 `controller` |
| [`duplexagent`](core/duplexagent.README.md) | 会话引擎、本地文本与语音轮次、MCP 和 A2A 协议适配 | `duplex_core` / `duplex_local` / `duplex_agent` |
| [`graph`](core/graph.README.md) | Pregel 图执行器公开的路由与节点能力类型 | `workflow` |
| [`memory`](core/memory.README.md) | 长期记忆、图记忆、轻量记忆和外部记忆 | 根契约始终存在；各记忆引擎按 `memory-*` 提供 |
| [`models`](core/models.README.md) | 消息、模型客户端、Provider、Prompt 和解析器 | 核心类型始终存在；Provider 按 feature 提供 |
| [`multi_agent`](core/multi_agent.README.md) | Agent team 配置、会话和 Team 实现 | `multi_agent` |
| [`plugin`](core/plugin.README.md) | 动态库插件管理与插件 C ABI 数据类型 | `plugin` |
| [`remote_agent_access`](core/remote_agent_access.README.md) | A2A / MQ 远程 Agent 访问抽象 | `runner` 或 `a2a_remote` |
| [`runner`](core/runner.README.md) | Runner、AgentRef 和 ResourceMgr 运行入口 | 始终存在；team/MCP 子能力随 feature |
| [`session`](core/session.README.md) | Agent、Workflow、Team 会话和流输出 | 始终存在 |
| [`store`](core/store.README.md) | KV、DB、消息、向量、索引、Embedding 和 Checkpoint | 核心接口始终存在；后端按 feature 提供 |
| [`sys_operation`](core/sys_operation.README.md) | 本地代码、命令和文件系统操作 | 始终存在 |
| [`tools`](core/tools.README.md) | Tool、执行上下文、本地函数和 MCP | 核心接口始终存在；本地函数和 MCP 按 feature 提供 |
| [`workflow`](core/workflow.README.md) | Workflow、节点、组件和校验 | `workflow` |

## 路径和兼容性

- `context`、`session`、`store`、`models` 和 `tools` 的核心模块面始终公开；Cargo feature 主要控制可选引擎、后端和 Provider。`duplexagent`、`graph`、`multi_agent`、`plugin`、`workflow` 则由顶层 feature 控制。
- 例如 `openjiuwen_core::models::BaseMessage`、`openjiuwen_core::tools::Tool` 这样的根门面路径是本文档的首选写法。
- `single_agent` 已拆分为私有的 `agent_base`、`react_agent` 和 `controller_agent`；技能实现位于私有的 `skills`，这些能力统一经 `agents` 门面公开。`foundation`、`context_engine` 等旧路径也不应作为新外部代码的导入路径。
- `pub(crate)` 子模块、测试夹具和 FFI 专用适配器没有列为公开 API。跨版本依赖时，应优先固定 crate 版本并以 Rustdoc 为最终签名来源。
- 公开 trait 的异步方法通常要求 Tokio runtime；Stream 返回值的生命周期、`Send` 约束和错误类型以 Rustdoc 签名为准。

## 相关入口

- [Rust API 总入口](Readme.md)
- [Rust API 旧入口与路径迁移](OpenJiuwen%20Rust%20API%20文档.md)
- [LongTermMemory 接口](core/memory/long_term_memory.md)
- [核心架构约束](../../../architecture/ARCHITECTURE.zh.md)
