# 补全 agent-core-rust 以原位替换 agent-core-java —— 实施方案

> 目标：使 `agent-core-rust`（`com.openjiuwen:agent-core-rust:0.1.12`）在 `Jiuwen-BBP` 工程里能**原位替换** `agent-core-java`，jiuwen-bbp 全量编译通过、demo 运行时行为与 java 版一致。
> 原则：**核心功能都用 rust 实现，java 只是对外提供接口（薄委托胶水层）**。

---

## 0. 现状结论（已查证）

### 0.1 jiuwen-bbp 对 agent-core-java 的依赖分布
jiuwen-bbp 直接 import 的 `com.openjiuwen.*` 类共 211 个，归位如下：

| 来源 jar | 数量 | 是否在取代范围 |
|---|---|---|
| `agent-core-java`（`com.openjiuwen`） | 104 | ✅ 取代范围 |
| `agent-core-java-cockpit`（`com.jiuwen`） | 105 | ❌ 不动，保留 |
| `agent-core-rust`（rust 版已有） | 38 | ✅ 已提供 |
| 未解析（内部类/通配 import） | 2 | 忽略 |

**结论**：jiuwen-bbp 不用 `agentevolving/agentteams/autoharness/deepagents/dev_tools`（rust 已删的 5 个顶层包），只依赖 `core/extensions/harness/spi`。取代范围=104 个 java 类，其中 **76 个 rust 版目前缺失**，需补全。

### 0.2 缺失的 76 个类（完整清单，0 遗漏）
全部在 `~/code/Jiuwen-BBP/openjiuwen_src` 源码中定位到，合计 14249 行 Java。按 java 子包分组：

| 子包 | 数 | 代表类 |
|---|---|---|
| `controller.schema` | 12 | ControllerOutput/Chunk/Payload, DataFrame, Event, EventType, InputEvent, Task, TaskCompletion/Failed/InteractionEvent, TaskStatus |
| `session.stream` | 9 | AsyncStreamQueue, CustomSchema, OutputSchema, StreamEmitter, StreamMode, StreamSchema, StreamWriter, StreamWriterManager, TraceSchema |
| `foundation.llm.schema` | 9 | AssistantMessage, AssistantMessageChunk, Audio/Image/VideoGenerationResponse, ModelClientConfig, ModelRequestConfig, SystemMessage, UserMessage |
| `controller.modules` | 9 | EventHandler, EventHandlerInput, EventQueue, TaskExecutor, TaskExecutorDependencies, TaskFilter, TaskManager, TaskManagerState, TaskScheduler |
| `runner.drunner.remoteclient` | 5 | ProtocolEnum, RemoteClient, RemoteClientConfig, RemoteClientFactory, RemoteClientProvider |
| `context` (+context.context/token/schema/processor) | 11 | ContextEngine, ContextUtils, SessionModelContext, ContextStats, ContextWindow, ModelContext, ContextProcessor, ContextEngineConfig, SimpleTokenCounter, TokenCounter |
| `singleagent.rail` | 3 | AgentRail, ModelCallInputs, RailExecutor |
| `controller` | 2 | Controller, ControllerConfig |
| `session` (+internal/checkpointer) | 5 | AgentSessionApi, InMemoryCheckpointer, AgentSession, Session, SessionContextHolder |
| `foundation.llm` (+model_clients/output_parsers) | 4 | Model, BaseModelClient, BaseOutputParser |
| `runner` (+drunner) | 3 | RunnerConfig, DistributedRunner |
| `singleagent` (+interrupt) | 2 | ControllerAgent, ToolInterruptException |
| `common` (utils/logging) | 2 | Loggers, SchemaUtils |
| `workflow` | 1 | WorkflowCard |
| `extensions.checkpointer.redis` | 1 | RedisConnectionConfig |
| `extensions.store.kv` | 1 | RedisStore |

### 0.3 rust 侧实现现状
- **rust core**（`crates/openjiuwen-core/src`，~9953 行）模块结构 `controller/context_engine/foundation.llm/session/single_agent/runner/sys_operation/extension.a2a` 与 java 包**一一对应**，核心骨架已存在。
- **rust core 覆盖度**（针对 76 类）：
  - 已实现可直接桥接：8 类（Controller→`controller/base.rs`, TaskManager→`task_manager.rs`, TaskScheduler→`task_scheduler.rs`, EventHandler/EventQueue/TaskExecutor→`controller/modules/*`, Model→`llm/model.rs`, AssistantMessageChunk→`llm/chunk.rs`）
  - 部分实现需补：5 类（BaseModelClient 缺多 provider/多模态, InMemoryCheckpointer 缺工作流存储, StreamEmitter/StreamWriterManager 缺协调层, ContextEngine 缺 processor 注册）
  - **rust 完全缺失需从零实现**：context 处理器子系统（ContextProcessor+8 个具体 processor / ContextUtils / SchemaUtils / SimpleTokenCounter）、rail 执行器（RailExecutor / AgentRail 反射 callback）、RedisStore、分布式 runner（DistributedRunner / RemoteClient）

### 0.4 jni 胶水层现状
- 只有 **9 个 `Jni*` 门面**含 native 方法（51 个 `#[no_mangle]` 入口）：`JniReActAgent/JniControllerAgent/JniCheckpointer/JniMcpClient/JniA2aClient/JniA2aServer/JniSysOperation` + `SysOperation` + `NativeLibLoader`。
- 其余 ~91 个 `com.openjiuwen.core.*` Java 类**全是纯 Java**（Lombok/Jackson），通过调 `Jni*` 门面间接进 rust。
- 现有 JNI 入口是**粗门面**（agent 级全流程），**没有** jiuwen-bbp 直接 import 的细粒度类（Controller/TaskManager/ContextEngine/StreamWriterManager...）对应的 native 入口。

---

## 1. 关键决策（已与用户确认）

1. **行为类全下沉 rust**：所有带逻辑的类（Controller/ContextEngine/SessionModelContext/RailExecutor/RedisStore 等）行为全部用 rust 实现，Java 类只保留薄签名 + native 委托。**不用 Java 重写行为逻辑兜底**。
2. **验证三道关**：每步验收 = ① `mvn` 编译 jiuwen-bbp（缺失类数下降）+ ② 运行时启动 demo（system-agent + 用例 echo/POI）+ ③ 关键类单元测试（对照 agent-core-java 行为）。
3. **不取代 cockpit**：`agent-core-java-cockpit`（`com.jiuwen`）保留，它继续依赖底层 jar（现在是 rust 版同名类）。

---

## 2. 工作量分层（按实现性质，不按补全顺序）

把 76 类按"实现性质"分四档（基于子代理逐类读源码判定）：

| 档 | 性质 | 数量 | 实现位置 | 工作性质 |
|---|---|---|---|---|
| **A** | 纯数据/POJO/枚举/常量 | 34 | Java only | 照搬 java 源（Lombok），**无 JNI、无 rust** |
| **B** | 配置/Builder | 10 | Java only | 照搬 java 源（含校验），**无 JNI、无 rust** |
| **C** | 行为类-rust 已实现 | 8 | rust 已有 + Java native 委托 | 新增 JNI 入口 + 薄 Java 类 |
| **C'** | 行为类-rust 部分实现 | 5 | rust 补全 + Java native 委托 | rust 补子模块 + JNI + 薄 Java |
| **D** | 行为类-rust 缺失 | 18 | rust 从零 + Java native 委托 | rust 新建子系统 + JNI + 薄 Java |

> A+B = 44 类（~5550 行）纯 Java 照搬，工作量机械、风险低。
> C+C'+D = 32 类（~10700 行 java 等价逻辑）是真正难点，rust 侧需补约 2500+ 行新实现。

---

## 3. 实施步骤（重排：先打 rust 地基，再贴 Java 表皮）

> **重排理由**：原顺序"先 A+B 照搬→再 C/C'/D rust"会卡死——A+B 数据类依赖 C/C'/D 行为类（`TaskExecutorDependencies`→`ContextEngine`/`TaskManager`；`OutputSchema`→`WorkflowChunk`→`CustomSchema`/`TraceSchema`；`BaseOperation`→sysop result+logging events）。行为类 Java 薄委托没建好，A+B 编译不过，依赖闭包越滚越大。实测：无差别整包复制会带入 212 个无关文件，把 4a context.processor、4d drunner 提前引爆。
> **新原则：先 rust 补能力（地基），rust 独立 `cargo test` 验证、不依赖 jiuwen-bbp；rust 地基齐了再一次性贴 Java 表皮，编译器驱动收敛。**
> P0 验证回路（jiuwen-bbp 切换依赖、76 缺失基线）已完成，中途不再跑 jiuwen-bbp 编译。

### 第 1 步：rust 补 D 档地基（rust 从零，独立 cargo 测试）

按子系统补 rust core，对照 agent-core-java 源码当 API/语义契约。每子组补完跑 `cargo test -p openjiuwen-core`。

- **1a 上下文处理器子系统**（最大缺口，~2500 行 rust）：rust 新建 `context_engine/processor/{mod,base,compressors,offloaders}.rs`（8 个具体 processor：CurrentRound/Dialogue/RoundLevel/MicroCompact/FullCompact/MessageOffloader/MessageSummaryOffloader/ToolResultBudget）+ `context_engine/context_utils.rs`（对应 ContextUtils）+ `common/schema_utils.rs`（对应 SchemaUtils）+ `context_engine/token.rs`（SimpleTokenCounter/TokenCounter）。
- **1b rail 子系统**：rust `single_agent/rail.rs` 补反射式 callback 构建（rust 用 trait 对象+注册表替代 Java 反射）+ 新建 `single_agent/rail_executor.rs`（before/after/onException + 重试）。
- **1c session 高层**：rust `session/session.rs` 扩展 preRun/postRun 幂等 + 交互；`session/agent_session_api.rs`。
- **1d 分布式 runner**：rust 新建 `runner/drunner.rs`（DistributedRunner）+ `runner/remote_client.rs`（RemoteClient 体系：MqRemoteClient/A2aRemoteClient）+ `runner/mq/`（MessageQueueBase + pulsar/fake）。
- **1e 扩展存储**：rust 新建 `extension/store/kv/redis_store.rs`（RedisStore 871 行逻辑：方法分发+类型强转+扫描+二进制检测）。
- 验收：`cargo test -p openjiuwen-core` 全绿；不碰 jiuwen-bbp。

### 第 2 步：rust 补 C' 档部分实现（rust 补全，独立 cargo 测试）

- `BaseModelClient`：rust `llm/client.rs` 补多 provider 工厂 + generateImage/Speech/Video。
- `InMemoryCheckpointer`：rust `checkpointer/inmemory.rs` 补工作流存储 + agent 执行钩子 + 深拷贝。
- `StreamEmitter` / `StreamWriterManager`：rust `session/stream.rs` 补 emit/close CAS + END_FRAME + 多 mode writer 协调层（与现有 mpsc 对齐）。
- `ContextEngine`：rust `context_engine/engine.rs` 补 processor 注册表（接入 1a 的 processor）+ ProcessorSpec + 多上下文池 + 状态 load/save。
- 验收：`cargo test -p openjiuwen-core` 全绿；不碰 jiuwen-bbp。

### 第 3 步：按 jiuwen-bbp 需要贴 Java 表皮（一次性，编译器驱动）

rust 地基齐后，一次性补 jiuwen-bbp 实际 import 的 76 个 Java 类：
- A+B 数据类（44）：精确照搬（**不整包、不截断**，逐文件完整复制，含内部 Builder 类），处理同包依赖。
- C 档（8）：薄委托 native+JSON，方法签名照搬 java 版。
- C' 档（5）+ D 档（18）：薄委托 native+JSON，接入第1-2步 rust 能力。
- 在 `crates/openjiuwen-jni/src/` 开细粒度 `#[no_mangle]` JNI 入口，沿用现有全局 tokio runtime + registry 模式。
- Java 专有机制（`SessionContextHolder` ThreadLocal、`RemoteClientFactory/Provider` ServiceLoader）保留纯 Java 壳，行为入口委托 rust。
- 验收：`./build.sh --install` → jni jar 装入 ~/.m2 → jiuwen-bbp `mvn compile` 缺失类 76→0；编译器驱动补缺口。

### 第 4 步：全量验收
1. jiuwen-bbp `mvn clean install -DskipTests` → BUILD SUCCESS（0 缺失类）。
2. `mvn test`（含 cockpit extension 单测）通过。
3. 启动 system-agent(+navi/finance) on agent-core-rust，跑 README 5 个用例（Matcher QA/车控、ReAct echo、并行工具、POI 委派），对照 java 版 trace 一致。
4. 前端 `http://<ip>:5173/` 联调流式对话。

---

## 4. 风险与注意

- **cockpit 传递依赖**：`agent-core-java-cockpit` 是已编译好的 jar，它的 `.class` 引用的是 `com.openjiuwen.core.*` 的类。rust 版必须保证这些类**签名（含泛型擦除后的方法描述符）逐字一致**，否则 cockpit 在运行时 `NoSuchMethodError`。编译期 jiuwen-bbp 不直接编 cockpit 源码，所以**编译通过 ≠ 运行时兼容**——第 4 步运行时验收是硬关卡。第 3 步贴 Java 时用 `javap` 对照 java 版与 rust 版方法签名。
- **反射**：java 版多处用反射（AgentRail callback、RedisStore 方法分发、ControllerAgent 配置合并）。rust 下沉后这些反射在 rust 侧用 trait 对象 + 注册表替代（第1步 1b/1e 处理）。
- **ThreadLocal / Java SPI**：`SessionContextHolder`(ThreadLocal)、`RemoteClientFactory/Provider`(ServiceLoader) 是 Java 专有机制，rust 无对应——Java 薄委托层保留这部分纯 Java 实现，行为仍委托 rust。
- **JNI 句柄与 tokio runtime**：现有 jni 用全局 tokio runtime + `GlobalRef` 持有 Java 回调。第 3 步新增细粒度 JNI 入口沿用同一 runtime/registry 模式（`registry.rs` 已有 react/controller agent 注册表，可扩展）。
- **中途无 jiuwen-bbp 反馈**：第 1-2 步靠 rust `cargo test` 保证质量，没有 jiuwen-bbp 编译反馈，这是用"地基独立可测"换来的合理代价。

---

## 5. 执行节奏

- **第 1 步**（D 档 rust 地基）按 1a–1e 五子组分轮，每轮 `cargo test` 独立验收；1a（context processor）和 1e（RedisStore）最重，各占一轮。
- **第 2 步**（C' 档 rust 补全）一轮，接 1a 的 processor。
- **第 3 步**（Java 表皮）一次性，编译器驱动收敛。
- **第 4 步**（全量验收）三道关：mvn 编译+测试、demo 启动+用例、前端联调。
