# jiuwen-core 架构约束

> 本文是 jiuwen-core 架构约束的唯一权威版本。根目录 `AGENTS.md` 与 `.claude/rules/jiuwen-core-openjiuwen-core-structure-rules.md` 是 Agent 规则入口，只引用本文，不重复维护架构正文。架构约束变更应先更新本文及对应机器门禁。

## 适用范围

本文约束 `crates/core/src` 下的全部 core crate 模块。原先以 git 子模块挂载的 `jiuwen-a2x`、`jiuwen-adf`、`jiuwen-awareness`、`jiuwen-context`、`jiuwen-memory`、`jiuwen-model-router` 已从仓库移除，不再存在范围外目录。

本文中的 `memory` 指 `crate::memory`，属于本仓库 core crate 的第 2 层。

这些约束适用于新增、重构、搬移和改签名等代码修改。适用范围内的生产代码必须满足依赖方向；规则未覆盖的新依赖不得先写代码再补解释。

## 分层

```text
第 5 层 入口与协议端点       a2a/server、runner
第 4 层 Agent 与流程编排     agent_base、react_agent、controller_agent、duplexagent、multi_agent、workflow
第 3 层 编排控制与执行内核   controller、graph、operator
第 2 层 会话与领域状态       session、context、memory
第 1 层 基础设施与领域数据   tools、models、store、sys_operation、plugin、skills
第 0 层 基础原语             common
```

依赖默认只允许从高层指向低层。层图不是同层模块之间的全连接关系；同层依赖默认禁止，只有本文明确列出的依赖边可以使用。

| 模块 | 层 | 职责与边界 |
| --- | --- | --- |
| `common` | 0 | 基础原语，不依赖任何同仓模块。 |
| `tools`、`models`、`store` | 1 | 工具接口与 schema、模型接口与数据、存储接口与默认实现。存储面和默认实现按接口分文件，放在同一 `store` 模块内。 |
| `sys_operation` | 1 | 系统操作卡片及本地执行运行时。 |
| `plugin` | 1 | 宿主侧动态库插件管理和插件 ABI；通过自身 ABI 类型表达边界，不依赖 `context`、`tools` 或 `models`。保留此模块及其分层归属。 |
| `skills` | 1 | 技能知识与资产面：`SKILL.md` 注册表、frontmatter 解析、GitHub 远程拉取与技能提示词文本。不是执行面（不含 `Tool::invoke`），因此不并入 `tools`。一级刀 `skills`，无二级刀，不依赖其他 feature；只进 `full`，故仅 L2 与默认档启用。对外路径仍只经 `agents::skills::*` 转发（历史公开路径兼容），`skills` 本体不属于第 4 层。 |
| `session`、`context`、`memory` | 2 | 会话、上下文引擎和记忆引擎。三者默认互不依赖，`context → session` 是唯一例外。 |
| `controller`、`graph`、`operator` | 3 | 任务调度、图执行内核、原子执行与优化。三者平行，彼此不依赖。 |
| `agent_base`、`react_agent`、`controller_agent`、`duplexagent`、`multi_agent` | 4 | Agent 编排。`agent_base` 是所有 agent 的基础契约且恒在；`react_agent` 是 `ReActAgent` 及其持久化运行时，整块随 `#[cfg(feature = "react_agent")]` 门控；`controller_agent` 是 `controller` 的 `BaseAgent` 适配器，整块随 `#[cfg(feature = "controller_agent")]` 门控；`duplexagent` 整块随 `#[cfg(feature = "duplex_core")]` 门控（`duplex_local` = `duplex_core` + `tools-mcp`；`duplex_agent` = `duplex_local` + `a2a_remote`，均蕴含本刀）。允许的带内依赖仅限本文明确列出的类型边。 |
| `workflow` | 4 | 流程编排，与 Agent 编排带平行，不享有 Agent 带内依赖例外。 |
| `a2a/server`、`runner` | 5 | 协议服务端点和运行入口。 |

`models.rs`、`tools.rs`、`store.rs` 是对应目录模块的模块根，不是独立分层模块。`agents` 是 `agent_base` / `react_agent` / `controller_agent` 三个模块的共同公开门面，分层随第 4 层 Agent 编排；`ReactTaskExecutor` 也经 `agents` 对外。

`skills` 的模块根是 `src/skills/mod.rs`（不新增 `src/` 根 `.rs`）。`agents::skills::*` 只是历史公开路径的转发命名空间，**不代表 `skills` 属于第 4 层**；crate 内消费方一律写 `crate::skills`。

`controller` 采用局部门控：`task`、`schema`、`config` 及其公开数据接口始终编译，保留
`agent_base::AgentResult.status` 对 `TaskStatus` 的依赖；`base`、`controller_access`、
`modules` 及其公开运行时接口随 `controller` feature 同进同出。调用方需要任务执行、
调度、任务管理或事件队列时，其 feature 必须带入 `controller`。`controller_agent`、
`duplex_agent` 已声明该依赖；`react_agent` 不自动启用 Controller 运行时。
`ReactTaskExecutor` 及其 `agents` 门面导出仅在 `react_agent` 和 `controller` 同时启用时可用；
不得为了保留共享数据而强制底座或独立 ReAct 启用运行时。

## 依赖规则

### Duplex 的源文件和模块归属

[Java 与 Rust 源文件清单](duplex-java-rust.csv)覆盖 Java 工程 `openjiuwen_extension/` 的 156 个双工相关主源码文件。`duplex` 有 48 个，`foundation` 有 36 个，`protocol` 有 72 个。每行指定一个独立的 Rust 主实现，辅助模块和 JNI 桥另列。文件对应关系用于定位代码，语义由跨内核测试验证。

- `duplex_agent/duplex/` 和 `duplex_agent/protocol/*/duplexagent/sessionadapter/` 属于第 4 层 `duplexagent`。会话循环仅使用本代快照，通过端口接收宿主能力。会话适配器要求 `duplex_core`，MCP 另需 `tools-mcp`，A2A 另需 `a2a_remote`，不能直接引用 `a2a` 或 `runner`。
- `sessionloop/async_react_loop.rs` 保留唯一的 `step` 入口，负责事件分发、冻结、提交和调度。同目录的 `round_transitions.rs` 处理输入、模型仲裁、输出和持久化确认，`tool_transitions.rs` 处理工具结果、批次和委派回复。三者在同一步内同步修改同一份会话状态，按顺序记录副作用，由执行器调用外部端口。
- Java `foundation` 的 36 个文件分布在 `common/`（3 个）、`models/`（29 个）、`context/`（1 个）、`controller/schema/`（1 个）和 `agent_base/rail/`（2 个）。Rust 不设顶层 `src/foundation/`。模型 HTTP 传输位于 `models/http/`，其 `mod.rs` 只声明模块，不计入映射。模型客户端位于 `models/model_clients/`，OpenAI 客户端私有实现位于其 `openai_client/` 子目录。
- `duplex_agent/protocol/mcp/foundation/tool/mcp/` 归属 `tools::mcp`，共享 SSE 解码归属 `common`。各层不通过这些目录增加上行依赖。
- `duplex_agent.rs` 通过 `openjiuwen_core::duplexagent` 公开双工接口。`DuplexReActAgent::for_sessions` 绑定 SDK 端口。端侧构造函数装配本地能力。两者都使用 `open_session`、`Session::submit` 和同一套 `SessionEngine` 调度。`SessionOutput` 按会话和 `inputId` 查找 `Endpoint`，交付每段增量和封口。完成回执只控制等待、清理和生命周期，不能生成第二份答复。
- `duplex_agent/duplex/agent/base.rs` 为 `DuplexReActAgent` 实现 `BaseAgent`。工厂为每次调用创建独立句柄并共享会话引擎。第 4 层的 `agents::agent_registry` 负责在专用实例和通用工厂之间选择，Runner 和 A2A Server 均可使用同一工厂。执行期间不持有注册表读锁。工具、提示词和 Rail 资源恢复由 `agent_base` 提供。双工实现不引用两种调用入口。
- `duplex_agent/duplex/voice/` 实现音频模型端口、工具调用解析和模型续轮。网络客户端仅在 `net-http` 下编译。`duplexagent::turns` 为单次输入绑定会话和端点。文本和语音都通过 `Session::submit` 进入同一邮箱。`AsyncReactLoop` 在正式用户轮并发发出 `Effect::Match` 和 `Effect::Generate`，调度可选的拒识 Matcher 和音频 FC。只有及时且无工具的静默命中能否决模型计划，拒识提交用户输入与 `<silent/>`。等待中的输入与可抢占的输入分别判断。本地语音绑定设置 `duplex.preemptActiveRound=false`，保留合并窗口中的排队资格，不能提前取消旧推理、工具答复或正在退避的重试。录音、接管与播报次序由 Android 宿主管理。独立的 `Session::evaluate` 只读入口不承担正式轮仲裁。
- 两个 App 的共用 Android 宿主 `mock_services/duplex-android-host` 统一管理录音、当前输入、前台接管、拒识恢复、补播排序、TTS、DVM 和回执话术。Java 和 Rust 后端共用宿主代码。JNI 只桥接单次输入、Matcher 回调、工具事实、分段输出和收尾信号，不持有设备运行时或跨实例的播报回调。
- `protocol::A2aCallAdapter` 将工具事实交给双工会话。它与普通 `protocol::RemoteAgent` 使用同一 `A2aRemoteClient`，按作用域维护已确认版本、路由和请求释放。`remote_agent_access` 的 Runner 代理保持独立，两个第 4 层模块之间没有新增依赖。
- [宿主补充清单](duplex-java-host-rust.csv)标注共用的 Java 代码、JNI 边界和端侧原生实现。检查脚本独立核对 10 个 Rust 辅助模块，包括本地输入绑定、检查点和模块声明。加上双工入口，`--check-build` 共核对 167 个编译输入。

在仓库根目录使用 Bash、Python 3.9+ 和仓库指定的 Rust 工具链运行[映射检查脚本](../../scripts/ci/check-duplex-alignment.py)。`JAVA_REPO` 指向包含 `openjiuwen_extension` 的 Java 仓库根目录。省略 `--java-root "$JAVA_REPO"` 可仅检查 Rust 侧和清单。加上 `--check-build` 后，脚本还会从同一次 Cargo 构建的依赖清单核对 134 个公共层源文件、16 个接入层主源码和双工入口。行为回归由单独的集成测试覆盖。

```bash
python3 scripts/ci/check-duplex-alignment.py --java-root "$JAVA_REPO" --check-build
cargo test --locked -p openjiuwen-core --test duplex_alignment
```

### 默认方向

- 任一模块不得依赖比自身更高的层。
- 同层模块默认互不依赖。第 2 层和第 3 层的同层边界尤其严格，不能因为目录相邻或调用方便而建立依赖。
- `tools`、`models`、`store`、`sys_operation`、`plugin` 不得依赖第 2 层同级之间的模块及以上模块；
- `session`、`context`、`memory` 不得依赖第 3 层及以上模块。
- `controller`、`graph`、`operator` 三者平行互不引用。
- 新增 `use`、类型别名、重新导出或桥接代码，只要引入了实际的模块依赖，就受同一规则约束。不得借助注册表、re-export 或桥接模块绕过依赖边界。

### 按模块允许的依赖

下表列出 crate 内允许的主要依赖；未列出的同层或上行依赖仍然禁止。表中的特例仅在明确的模块、类型和文件范围内有效。

| 模块 | 允许的 crate 内依赖 | 主要禁止项 |
| --- | --- | --- |
| `common` | 无 | 不得依赖任何同仓模块。 |
| `tools` | `common` | 不得依赖同层 `models`、`store`、`sys_operation`、`plugin`、`skills`，以及第 2 层及以上模块。 |
| `models` | `common`；仅可从 `tools::tool_info` 使用 `ToolInfo`、`McpToolInfo` | 不得依赖 `tools` 的其他接口、同层其他模块，或第 2 层及以上模块。 |
| `store` | `common`、`models` | 不得依赖 `memory` 或其他同层模块及第 2 层以上模块。测试代码中的既有例外按“测试代码记录项”处理。 |
| `sys_operation` | `common` | 不得依赖其他第 1 层模块或第 2 层及以上模块。 |
| `plugin` | 无 crate 内依赖 | 插件行为边界通过自身 ABI 类型表达；不得依赖其他第 1 层模块。 |
| `skills` | `common` | 不得依赖其他第 1 层模块或第 2 层及以上模块。消费方为 `agent_base`、`react_agent`、`multi_agent`（均为下行）与 `agents` 门面。 |
| `session` | 第 1 层全部、`common`；另允许 `models`、`store` 面 | 不得依赖 `context`、`memory`、第 3 层及以上模块。 |
| `context` | 第 1 层全部、`common`；可依赖 `session` 接口 `BaseSession`、`AgentSessionApi` | 不得依赖 `memory`、第 3 层及以上模块；`session` 不得反向依赖 `context`。 |
| `memory` | 第 1 层全部、`common` | 不得依赖 `session`、`context`、第 3 层及以上模块、进程级端口或 `openjiuwen-harness`。存储接口使用 `crate::store`。 |
| `controller` | 第 2 层全部、`common`；仅限 `agent_base` 的 `AgentCard`、`BaseAbilityManager` | 不得依赖 `graph`、`operator`、`react_agent`、`controller_agent`、`duplexagent`、`multi_agent`、`workflow`、`runner`、`a2a` 或桥接/注册表端口。 |
| `graph` | 第 0 至第 2 层 | 不得依赖同层模块、第 4/5 层、`a2a`、`runner` 或进程级端口。主要由 `workflow` 消费。 |
| `operator` | 第 0 至第 2 层 | 不得依赖同层模块、第 4/5 层、桥接/注册表端口。可由 `agent_base` 消费。 |
| `agent_base` | 第 0 至第 2 层全部、`common`、`operator`；`global_resource_registry` 的工具视图；仅 `controller::task::TaskStatus` 一型；`remote_agent_access` 的 A2A 半边（仅 `a2a_remote` feature 下的 `ability.rs` 远端派发分支） | 不得依赖 `controller` 的其余部分、`react_agent`、`controller_agent`、`duplexagent`、`multi_agent`、`workflow`、`runner`、`a2a`、`agents`；`remote_agent_access` 仅限上述刀控分支，`crate::a2a` 直连仍禁。 |
| `react_agent` | 第 2、3 层、`common`；`agent_base`；`global_resource_registry` 的工具视图 | 不得依赖 `controller_agent`、`duplexagent`、`multi_agent`、`remote_agent_access`、`a2a` 或 `runner`。整块随 `react_agent` 刀门控，注册表与运行时同进同出。 |
| `controller_agent` | 第 2、3 层、`common`；`agent_base` | 不得依赖 `react_agent`、`duplexagent`、`multi_agent`、`workflow`、`runner`、`a2a` 或 `agents`。整块随 `controller_agent` 刀门控，注册表同进同出。 |
| `duplexagent` | 第 2、3 层、`common`、`agent_base`、`global_resource_registry` 的工具视图 | 不得依赖 `react_agent`、`controller_agent`、`multi_agent`、`runner`、`remote_agent_access` 或 `a2a`。远端请求通过协议适配器和宿主传输端口完成。 |
| `multi_agent` | 第 2、3 层、`common`；`agent_base`；`react_agent::ReActAgent`（supervisor 一型）；`global_resource_registry`、`multi_agent_bridge` | 不得依赖 `duplexagent` 或 `runner`。 |
| `workflow` | 第 0 至第 2 层、`graph`；`agent_base`；`global_resource_registry` 的模型视图 | 只有 `workflow/components/` 可依赖 `react_agent`；`workflow` 其他部分不得依赖 Agent 编排模块。 |
| `remote_agent_access` | `a2a/client`、`a2a/common` 的共用接口 | 不得依赖 `a2a/server` 或第 4 层及以上模块。消费方限 `runner/server_adapter`（只取 `dmq` 面）与 `agent_base`（只取 A2A 半边，随 `a2a_remote` feature）。 |
| `a2a/client` | 仅下层接口 | 不得依赖 `a2a/server`、`runner`、Agent 编排层或其他上层模块。 |
| `a2a/server`、`runner` | 第 2 至第 4 层；按需经 `remote_agent_access` 使用客户端接口 | `global_resource_registry` 和 `multi_agent_bridge` 不得反向依赖 `runner`。 |

## 明确允许的例外

以下依赖边是经过评审确认的规则组成部分。例外不能类推到相邻模块、相似类型或新文件。

> 状态注记（2026-11-01，《jiuwen-core-agent基础能力抽取-方案与计划》C01–C08 已落地）：
> `agent_base` / `react_agent` / `controller_agent` 三模块已独立，三个实现模块整块随同名
> feature 刀门控，`ReactTaskExecutor` 经 `agents` 对外，上文各表与实现一致。其中 C03b 把
> `skills` 从 agent 侧下沉为第 1 层模块 `src/skills/`；C04c 只重组 `agent_base/rail/` 内部
> 文件（薄门面 + `builtin/` 分家），上面登记的 cfg 例外路径随之从 `rail/mod.rs` 收窄到
> `rail/agent_ref.rs`。旧名 `single_agent` 作为模块路径已全仓归零，仅余 4 处非模块字面量：
> `common/runner_config.rs` 的默认 topic 模板（与 Java `DistributedConfig` 逐字对齐的 wire
> protocol）、dmq 测试断言，以及两处镜像 Python 用例名。

| 依赖边 | 允许范围 |
| --- | --- |
| `models → tools` | 仅 `tools::tool_info::{ToolInfo, McpToolInfo}`。`models` 不得依赖 `tools` 的其他类型或接口。 |
| `store → models`、`session → models` | 仅作为基建数据面使用，例如模型消息类型；不构成同层模块之间任意互引的许可。 |
| `context → session` | 单向使用 `BaseSession`、`AgentSessionApi` 接口。`session → context` 和 `context → memory` 均不允许。 |
| `session → store` | Session 持有检查点句柄并实现 `CheckpointSession` 数据视图；这是第 2 层到第 1 层之间明确登记的边。 |
| `duplexagent → agent_base`、`multi_agent → agent_base`、`controller_agent → agent_base` | 仅限编排必须的类型面，且由调用方自建或包装实例，不得借此经注册表取得实例。纯常量或便利包装不适用此例外。反向 `agent_base → duplexagent`、`duplexagent → multi_agent`、`multi_agent → duplexagent` 均不允许。 |
| `multi_agent → react_agent` | 仅 `react_agent::ReActAgent`（`supervisor_agent.rs` 镜像 Python 多重继承）。`multi_agent` 不得依赖 `react_agent` 的其他类型。 |
| `controller ↔ agent_base` | 全局唯一的第 3/4 层双向边。`controller` 侧只使用 `agent_base` 的 `AgentCard`、`BaseAbilityManager`；`controller` 对其他第 4 层及以上模块仍禁止依赖（含 `react_agent` / `controller_agent`）。由 `arch_controller_layers.rs` 逐项校验。 |
| `workflow/components → react_agent`、`workflow/components → agent_base` | 仅 `workflow/components/` 下的组件。`workflow` 的 engine、门面、base、config 等其他部分不得依赖 Agent 编排层。 |

### 端口与远程访问

- `remote_agent_access` 是 Agent 远程访问到 `a2a/client` / `a2a/common` 的下沉接口面。消费方为 `runner/server_adapter`（只消费 `dmq` 面）与 `agent_base`（只消费 A2A 半边，随 `a2a_remote` feature；`crate::a2a` 直连仍禁，仅经 `ability.rs` 的远端派发分支消费）。`react_agent` / `controller_agent` 对 A2A 面零接触。
- `global_resource_registry` 是进程级 A 类资源端口。`tools`、`models`、`agents` 三个视图来自同一个 `ResourceMgr`，在 `Runner::global()` 初始化。合法消费方是 Agent 编排层、`runner`，以及 `workflow/components/` 中的模型视图使用方。
- 端口自身允许依赖 `common`、工具视图 `tools::Tool`、模型视图 `models::model::Model` 和 `agent_base` 的 `AgentCard`、`BaseAgent`、`AgentFactory`。其他第 2 层及以上依赖禁止；不得反向依赖 `runner`。旧名 `global_tool_registry`、`global_model_registry` 是 re-export 别名，仍按同一端口黑名单检查。
- `multi_agent_bridge` 是 B 类运行时端口，只承载 `TeamAgentExecutor` 和 `TeamEvents` 两类依赖运行时单例的能力。由 `multi_agent` 和 `runner` 消费；端口只使用 `common` / `session` 类型，不存在 Agent 编排层例外。未安装 runner 时返回 `None` 是合法状态，端口不得反向依赖 `runner`。
- 不能为了规避分层约束，将依赖包装进全局注册表、`multi_agent_bridge`、re-export 或新的桥接模块。

## 外部子系统与存储面

- 未移植的 `retrieval` 子系统不得通过 `use` 引入。需要的数据配置和结果模型应由本地类型表达，行为能力通过注入 trait 提供，由调用方注入实现，测试使用替身。
- 已移植的 `crate::memory` 对尚未移植的存储/检索能力沿用本地类型加注入 trait 的边界。长期记忆相关 trait 和镜像类型归 `crate::memory`；`workflow/components/resource/long_term_memory.rs` 只保留薄 re-export，不直接依赖 `memory`。
- KV、DB、Message、Vector、MemoryIndex、Embedding、Reranker 七类存储面归 `store` 第 1 层；接口 trait、值类型和默认实现按接口分文件放在 `store`。`store` 不得依赖 `crate::memory`。图谱存储面 `GraphStore` 留在 `memory/graph/`，不随七类存储面迁移。
- 外部 crate（例如 `reqwest`、`rusqlite`）不属于 crate 内模块依赖边；是否新增或调整生产依赖仍须遵循仓库的第三方依赖约定。

## 测试代码记录项

架构目标是生产代码零违例。架构门禁扫描生产代码时会忽略 `#[cfg(test)]` 后的测试代码；测试中的跨层引用不能因此被当作生产依赖，但新增测试例外也必须明确记录在权威规则中。

当前测试代码中的登记项包括：`store/checkpoint` 测试对 `session` 的引用、`session` 测试对 `graph::GraphInterrupt` 的引用、`global_resource_registry` 测试对 `runner` 的引用，`duplex_agent/duplex/voice/voice_agent_turn_executor.rs` 的本地工具集成测试对 `runner::Runner` 的引用，以及 `agent_base/rail/builtin/memory_rail.rs` 测试对 `react_agent::ReActAgent` 的引用。修改或清理这些项目时同步更新权威规则的在案表。注释或文档中的路径说明不是代码依赖，机器门禁结果优先于粗略 grep 结果。

## 架构门禁与验证

以下集成测试是当前分层约束的机器门禁：

- `crates/core/tests/arch_store_layers.rs`
- `crates/core/tests/arch_memory_layers.rs`
- `crates/core/tests/arch_multi_agent_layers.rs`
- `crates/core/tests/arch_graph_independence.rs`
- `crates/core/tests/arch_controller_layers.rs`
- `crates/core/tests/arch_skills_layers.rs`
- `crates/core/tests/arch_agent_base_layers.rs`

从仓库根目录运行与改动模块对应的测试，例如：

```bash
cargo test -p openjiuwen-core --locked --test arch_store_layers
```

涉及 feature 拓扑时，还要确保 feature 方向与分层一致，二级 feature 只在同一模块内单向依赖，并运行：

```bash
bash scripts/ci/feature-matrix.sh
bash scripts/ci/feature-gate-l0.sh
```

模块整块门控（`react_agent` / `controller_agent` / `duplexagent`）时，引用方必须**蕴含**被门控模块的 feature；`feature-matrix.sh` ③ 逐刀单独开是硬验收，任何引用方漏补蕴含关系都会在那里变红。已登记的蕴含缺口只有一处：`a2a_server` 闭包显式带 `controller_agent`（A2A executor 的 controller 分支）。门面 `agents.rs` 必须对每个跨刀导出逐项挂同名 `cfg`，不得依赖"模块恒在"的旧口径。

架构门禁会剥除注释并按生产代码口径扫描；遇到与简单 grep 不一致时，以门禁测试为准。不得通过删除断言、扩大白名单、缩小扫描面或把生产引用移入测试模块来规避门禁。

## 修改流程

1. 修改 `crates/core/src` 前先确认模块职责、所属层级和当前允许依赖；不要只按目录结构推断层级。
2. 新的跨层依赖或类型/trait 搬移，先判断“主题跟接口表达，归属跟机制走”：根据类型的消费者和机制的实际所有者决定归属。
3. 对规则未覆盖的新模块或依赖诉求，先形成架构决策并更新本文、允许依赖表和对应门禁，再实现代码。不能仅为让实现通过而放宽规则。
4. 修改现有例外时保持范围精确，并同步更新本文、架构测试及受影响的调用方。
5. feature 拓扑必须与模块分层同向；验证对应架构测试和 feature 检查脚本。

## 规则索引

- [AGENTS.md](../../AGENTS.md)：Codex 及其他 Agent 的仓库规则入口。
- [Claude Code 规则入口](../../.claude/rules/jiuwen-core-openjiuwen-core-structure-rules.md)：引用本文，不重复定义架构约束。
- [Rust 编译特性与功能裁剪](rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)：Cargo feature、档位矩阵与按 feature 编译约束；JNI/Android 见 [JNI 专篇](rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)。
- [core 架构测试目录](../../crates/core/tests/)：可执行的分层门禁。
- [feature 检查脚本目录](../../scripts/ci/)：feature 组合和 L0 检查。
