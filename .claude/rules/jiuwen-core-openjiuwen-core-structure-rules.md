# jiuwen-core · openjiuwen-core crate 结构规则（依赖分层约束）

> **权威本**（`jiuwen-core/.claude/rules/`）：分层规则的**唯一权威**——随代码评审、随仓库分发，
> **修订在此进行**。`~/code/hupii_docs/jiuwen-core-openjiuwen-core-structure-rules.md` 是**归档副本**
> （供文档检索用，勿在其中单独演进）；此处改完再整份拷一份过去，保持镜像。
>
> **本文件只留当前有效的约束与在案口径**；修订过程与定层论证见 `git log` 与
> `~/code/hupii_docs/jiuwen-core-*-方案与计划.md`。
>
> **适用范围**：`openjiuwen-core/src` 下**非 `jiuwen-` 前缀**的模块。`jiuwen-a2x` / `jiuwen-adf` /
> `jiuwen-awareness` / `jiuwen-context` / `jiuwen-memory` / `jiuwen-model-router` 六个目录
> **不在约束范围内**（外部代码仓，不读不写）。文中 `context` 即当前 `crate::context`
> （旧名 `crate::context_engine` 已无残留）。
>
> **效力**：**约束性规则**——适用范围内模块此后的一切代码修改（新增 / 重构 / 搬移 / 改签名）
> 都不得违反 §2 的依赖方向；出现规则未覆盖的模块或新的依赖诉求时，**先补本规则再动代码**（§7.3）。
>
> **配套核查**：《jiuwen-core-models-tools-session-store依赖收紧-方案与计划》§3/§5
> （历史违例 #1–#13 的逐条处置过程见该文，本文 §5 只留结论）。

## §1 分层总图

```
第5层  入口与协议端点     a2a/server, runner
              │
第4层  agent 编排/流程编排  duplexagent, single_agent, multi_agent★, workflow
              │
第3层  编排控制与执行内核   controller, graph, operator
              │
第2层  会话与领域状态     session, context, memory
              │
第1层  基建（领域数据与存储） tools, models, store, sys_operation, plugin
              │
第0层  基础原语          common
```

依赖只允许**自上而下**（上层 → 下层）；**同层之间无依赖**，唯 §3 注记列举的特例除外。

**各模块层位**

| 模块 | 层 | 说明 |
|---|---|---|
| `common` | 0 | 基础原语；不依赖任何同仓模块 |
| `tools` / `models` / `store` | 1 | 工具面与 schema / 模型面 / **存储基座**——存储的**面**（trait + 值类型）与**默认实现**同层分文件存放（`<面>/mod.rs` 放面，`<面>/<实现>.rs` 放实现），一面一目录 |
| `sys_operation` | 1 | 系统操作卡片与本地执行运行时（`SysOperationCard` 承 `common::schema::BaseCard`） |
| `plugin` | 1 | 宿主侧动态库插件管理器 + 插件 ABI（自持 `ContextEngineVTable` / `ToolSearchVTable` / `ModelPolicySnapshot` 三套 ABI 类型，不命名 `context` / `tools` / `models`）。口径：**保留并定层，不删** |
| `session` / `context` / `memory` | 2 | 会话 / 上下文引擎 / 记忆引擎；**三者互不引用**（唯一例外见 §3） |
| `controller` / `graph` / `operator` | 3 | 任务执行调度面 / 图引擎执行内核 / 原子执行与优化单元；**三者平行、互不引用** |
| `duplexagent` / `single_agent` / `multi_agent` | 4 | agent 编排**带**；**带内互引合法**（见下） |
| `workflow` | 4 | 流程编排；**与 agent 带平行、不在带内**（故不适用带内豁免） |
| `a2a/server` / `runner` | 5 | 协议端点与入口 |

★ `multi_agent` **已落地**（2026-10-04，M00–M22 全量；方案见《jiuwen-core-multiagent-方案与计划》）
——层位与依赖**照本文生效**，不再有"规则先行"的过渡态。（原注记「尚未落地」于 2026-10-12 复核更正。）

> **团队编排 crate 已迁出本仓（2026-11-01）**：原 `crates/agent-teams` 整体移至
> `jiuwen-swarm/crates/agent-teams`，core 侧不再有编排层、也不再有任何团队概念（`store::team`
> 与 `store::db::BaseDbStore::execute_batch` 一并删除）。本文件的跨 crate 条款与 §2 规则五随之撤销；
> 新位置的依赖方向由该 crate 自己的 `tests/arch_dependency_direction.rs` 把守。迁出清单见
> `docs/jiuwenswarm-rust-team-work/09-agent-teams-relocation.md`。

**第 4 层视为一个带**：`duplexagent` / `single_agent` / `multi_agent` **带内互引合法**，但**尽量少相互引用**、
仅限编排必需的类型面，后续重构逐步消灭。**带边界不外溢**——`duplexagent` / `single_agent` 不得引用
`multi_agent`，`single_agent` 也不得引用 `duplexagent`（§6 断言九 / 断言十六）。

**门禁五件**（§6 断言的**权威口径**：源码扫描 + 剥注释 + 首个 `#[cfg(test)]` 截断 + 扫描面自检）：
`tests/arch_store_layers.rs` / `arch_memory_layers.rs` / `arch_multi_agent_layers.rs` /
`arch_graph_independence.rs` / `arch_controller_layers.rs`。

## §2 规则原文（四条 + 规则四之二）

**规则一（主干分层）**

```
{a2a/server, runner}
    --> {duplexagent, single_agent} --> controller
        --> {session, context, memory}
            --> {tools, models, store}
                --> common
```

即：`a2a/server` 与 `runner` 是最顶层消费方；`duplexagent` / `single_agent` 依赖编排控制；
`controller`（任务执行与调度面）依赖会话域；`session` / `context` / `memory` 依赖基建；
`tools` / `models` / `store` 只依赖 `common`（+ §3 注记的拍板边）。

第 3 层 `{controller, graph, operator}` 三者**平行、互不引用**；`workflow`（第 4 层）与 agent 编排带
平行，不属带内——四者都不在这条主链上，出边一律**下行**（见 §4 对应行）。`controller` 与第 4 层
`single_agent` 之间有一条**成对边**，是全局**唯一**的双向跨层边（§3 注记的成对例外）。

**规则二（远程访问旁路）**

```
{duplexagent}、runner/server_adapter --> remote_agent_access --> a2a/client
```

即：agent 编排层不直接 import `a2a/client`，一律经 `remote_agent_access`；`remote_agent_access`
允许消费 `a2a/client` 与 `a2a/common` 的**共用面**（实测清单：`a2a::client::LfA2aClient`、
`a2a::common::{a2a_json_trace_log, a2a_timing_log}`、`a2a::{client_stream, event_merger, spec_mapper,
transformer, A2aClient, A2aClientConfig, DEFAULT_TIMEOUT}`），**`a2a/server` 不在其中**。

消费方**只有两个**（2026-10-11 收窄）：`duplexagent`（**两半都取**：A2A 半边 + `set_final_output_flush_hook`）
与 `runner/server_adapter`（**只取 `dmq` 半边**、零 `crate::a2a`）。**`single_agent` 零命名**——
它对 a2a 面**零接触**（§6 断言三禁其直连 `crate::a2a`，断言十七断掉其经旁路）；日后确需接入，
**先补本条再动代码**（§7.3）。

推论：**`a2a` 模块被此规则拆为两个定位**——`a2a/server` 属第 5 层（入口）；`a2a/client`（连同
`a2a/common`）属被旁路消费的下沉接口面（**不得反向依赖第 4 层及以上**）。

**成文例外（文件级）**：`duplexagent` 的三个远程 A2A 实现文件可**直连同一组面**——名单与边界见 §3。

**规则三（进程级 ResourceMgr 视图族端口）**

```
{duplexagent, single_agent, multi_agent} --> global_resource_registry
```

即：`global_resource_registry` 是进程级**读端口族**——`tools` / `models` / `agents` 三个视图取景自
**同一个 `ResourceMgr`**（安装自 `Runner::global()`，单次 `init` 装三槽）。agent 编排层（含
`multi_agent`）消费它；`multi_agent` 另有 agent 视图的写路径（`add_agent`）与工具视图的 tag 写
（`add_tool_with_tag`，handoff 容器注入 `HandoffTool`）。**session / 基建层不得引用。**

旧名 `global_tool_registry` / `global_model_registry` 为该文件两个视图的 **re-export 别名**，
路径不变、语义不变（黑名单两个名字都要盯）。

**规则四（runner 消费视图族端口）**

```
runner --> global_resource_registry
```

即：入口层 `runner` 也是视图族端口的合法消费方，与规则三的 agent 编排层并列（安装点本就在
`Runner::global()`）。session / 基建层仍然不得引用。反向（端口 → runner）**不存在**。

**规则四之二（B 类端口 `multi_agent_bridge`）**

```
{multi_agent} --> multi_agent_bridge
runner        --> multi_agent_bridge
```

即：A 类解决「注册表」（注册 / 解析 agent、挂工具，全部落在 `ResourceMgr` 上），B 类解决两件
**不落在 `ResourceMgr` 上**的 runner 运行时单例能力——路由消息要真的跑 agent（`TeamAgentExecutor`）、
收到 P2P/Pub-Sub 要触发回调（`TeamEvents`）。分工判据：**背靠运行时单例的走端口**。安装点同 A 类
（`Runner::global()` 的 `get_or_init`，`OnceLock` 幂等）；未安装一律 `None`（「没起 runner」是合法状态）。
**本端口无 `single_agent` 例外**（它只命名 `session::Session`）；runner 侧两个 `impl` 落在
`runner/agent_team_bridge.rs`。反向（端口 → runner）不存在。

~~**规则五（团队编排 crate 的单向依赖）**~~ —— **2026-11-01 撤销**：编排 crate 已迁至
`jiuwen-swarm/crates/agent-teams`，core 不再有跨 crate 的编排边。见 §1 的迁出注记。

## §3 规则注记（既有拍板的合法边）

以下边不在四条规则的字面内，但已经过评审拍板为合法，视同规则的一部分：

| 边 | 允许范围 / 边界 |
|---|---|
| 第 4 层**带内边** `duplexagent → single_agent`、`multi_agent → single_agent` | 第 4 层视为一个带，带内互引合法；**仅限编排必需的类型面**（编排方**自建 / 包装**实例，非经注册表取实例）。**尽量少、后续逐步收敛**。**判据按字面执行**：「端口消不掉类型依赖」——纯常量与便利包装一律走下沉或用本层自持，**不得**再援引本行。`multi_agent` 侧不横向再连 `duplexagent`。**带边界不外溢**：`duplexagent` / `single_agent` 不得引用 `multi_agent`（§6 断言九）；`single_agent` 也不得引用 `duplexagent`（§6 断言十六，**例外为文件级**：`single_agent/rail/mod.rs` 整文件除名——其中的 `AgentRef::as_duplex_host_agent` 随 `#[cfg(feature = "duplex_agent")]` 门控，粗口径 grep 不剥 cfg） |
| 第 1 层组内 `models → tools::tool_info` | **仅** `ToolInfo` / `McpToolInfo` 两型（模型侧必绑工具 schema：`ToolInfo` 即送给 LLM 的函数声明 `to_openai_tool()`）。这两个 schema 型按上游 Java 归属（`com.openjiuwen.core.foundation.tool.schema`）**留在 `tools`**，故不走"面下沉"。`crate::tools` 的其余面（`ToolCard` / `Tool` trait / `service_api` / `mcp`）**仍不得被 `models` 命名**；反向 `tools → models` 零，此边**不构成环** |
| 第 2 层组内 `context → session` | **单向、无环**，且消费的是**接口**而非实现（`BaseSession` / `AgentSessionApi`）。依据「领域内必绑」——上下文引擎的执行面就是会话。反向 `session → context` 不允许。**边界**：`context → memory` 不在此豁免内 |
| 第 1–2 层**基建面引用** `store → models`、`session → models` | 合法（`models` 属基建数据面：`BaseMessage` 等） |
| 第 3–4 层**成对例外** `controller ↔ single_agent` | 全局**唯一**双向跨层边，依据「上游 Java 包结构强制的类型环」：`AgentCard` 与 `AgentResult.status` 下行命名 `controller::task::TaskStatus`（本就合法）；反向 `controller` 侧就地**自建** `ReActAgent` / `ReActAgentConfig` 并读 `AgentCard` / `BaseAbilityManager`（判据同带内边）。**边界**：`single_agent` 侧白名单**四型**（`BaseAbilityManager` / `AgentCard` / `ReActAgent` / `ReActAgentConfig`），由门禁 `tests/arch_controller_layers.rs` **逐行判定**；`controller` 对 `duplexagent` / `multi_agent` / `workflow` / `runner` / `a2a` / 旁路端口 / 同层 `graph` 与 `operator` 仍**一律禁名**。**去耦方向（留白，不属本条）**：controller 的原子执行若改用第 3 层 `operator` 面，四型白名单可逐步收窄 |
| 规则二**成文例外**（文件级）`duplexagent → a2a` | **仅三个文件**可直连 `a2a/client` + `a2a/common`——`duplexagent/remote_a2a_stream_bridge.rs`、`duplexagent/delegation/remote_a2a_progress_event_parser.rs`、`duplexagent/delegation/remote_agent_delegation_rail.rs`（三者在 Java 侧即 `com.openjiuwen.core.duplexagent` 包内，端口消不掉这层类型依赖）。**仅此两个面**（**`a2a/server` 仍禁**）；`duplexagent` 其余文件照旧受 §6 断言三约束（除名后剩余命中即违例）；同族新文件**须先补规则** |
| `session → store` | 规则一第二、三层之间**唯一显式跨层边**：Session 持检查点句柄、实现 CheckpointSession 数据视图 |
| `workflow/components → single_agent` | **仅限 `workflow/components/` 内的组件**（ReAct 门面组件**自建** `ReActAgent` / `AgentCard` / `ReActAgentConfig`，非经注册表取实例，故不适用"背靠运行时单例走端口"判据）。上游本就是 workflow↔single_agent 循环，Rust 侧单向后**无环**——`single_agent` 从不命名 `crate::workflow`。**`workflow` 的其余部分（`engine` / 门面 `workflow.rs` / `base` / `config`）不得引用 `single_agent`**——§6 断言八即其边界 |
| 外部子系统 `retrieval`（**不移植**） | **不以 `use` 引用**：所需数据面（config / 结果模型）镜像为本地 struct，行为面收敛为**注入 trait**（配置字段或构造参数持 `Arc<dyn …>`），实现由调用方提供、测试用替身 |
| 外部子系统 `memory`（**已移植**，即 `crate::memory`） | 内部沿用注入面许可：其下游未移植的存储 / 检索面（`foundation.store` 七个 ABC、`retrieval` 嵌入）镜像为本地 struct + 注入 trait。`workflow/components/resource/long_term_memory.rs` 的 `trait LongTermMemory` 与镜像类型已**下沉** `crate::memory`，该文件改**薄壳 re-export**；`components/resource/` 对 `memory` **零 `use`** |
| **存储面归位**（`store` 持面与实现） | 七个存储面（KV / DB / Message / Vector / MemoryIndex / Embedding / Reranker）由 `memory/storage/` **上收第 1 层 `store/`**，另有 `checkpoint`（会话检查点）；依据 §7.2「归属跟机制走」。**面（trait + 值类型）与默认实现同层分文件**存放。**`store → reqwest` / `rusqlite` 属外部 crate**，非 crate 内模块边，不触分层判据。**`store` 不得命名 `crate::memory`**；`memory` 图谱面 `GraphStore` **不随归位**，留在 `memory/graph/`（**特例，非规则例外**） |

## §4 合法依赖速查表

| 模块 | 允许依赖（crate 内） |
|---|---|
| common | —（无） |
| tools / models / store（**第 1 层**） | common；`models` 另可命名 `tools::tool_info::{ToolInfo, McpToolInfo}`（§3）+ `store → models` / `session → models` 类基建面引用（§3）；store 另有测试内 session 引用（§5 在案）；**三者均不得命名 `graph` / `operator`**（第 3 层）、**不得**命名第 2 层及以上任何模块、**也不得**命名同层 `sys_operation` / `plugin`；**store 另持存储面与默认实现同层存放**（§3；`reqwest` / `rusqlite` 属外部 crate，不在本表口径内） |
| sys_operation（**第 1 层**） | common；**不得**命名第 2 层及以上，也不得命名同层 `tools` / `models` / `store` / `plugin`。被第 2 层 `context` 与第 5 层 `runner` 消费，皆下行 |
| plugin（**第 1 层**，保留不删） | —（**零 crate 内出边**；行为面只经自身 ABI 类型）。**消费方口径 2026-10-13 实测更正**：crate 内唯一消费方是第 2 层 `memory/external/plugin_provider.rs`（`use crate::plugin::{LoadedPlugin, OpenJiuwenConfig, PluginManager}`，随 `feat/external-memory-plugin` 合入；旧记「全 crate 零消费方」已失效）——L2→L1 下行合法；另有 workspace 四个 `plugins/` cdylib 经 `openjiuwen_core::plugin::…` 消费。定层后任何上层可合法消费它；它自身若要命名第 1 层同层模块，须先补规则（§7.3） |
| session / context（**第 2 层**） | 第 1 层全部 + common；**不得**命名 `graph` / `operator`（第 3 层）及以上任何模块；**两者之间的单向边 `context → session` 合法**（§3），反向 `session → context` 仍为零且不允许 |
| memory（**第 2 层**） | 第 1 层全部 + common；**不得**依赖任何第 3 层及以上（controller / `graph` / `operator` / workflow / single_agent / duplexagent / multi_agent / runner / a2a / remote_agent_access）或两个端口（`global_resource_registry` / `multi_agent_bridge`）——断言十/十三；**不得**依赖 `openjiuwen-harness` crate（断言十一，core→harness 成环禁止）。与同层 `session` / `context` **互不引用**（`memory` 的 `session_id` 只作字符串参数，不命名 `crate::session` 类型）。**七个存储面已上收 `crate::store`**（§3）——memory 侧改为消费 `crate::store` 的面，方向 L2→L1 合法 |
| controller（**第 3 层**） | 第 2 层全部 + common；**不得**命名同层 `graph` / `operator`，也不得命名 `duplexagent` / `multi_agent` / `workflow` / `agents` / `runner` / `a2a` / 旁路端口 / `jiuwen_`；**唯一例外**：`single_agent` 侧白名单**四型**（§3 成对例外）。**门禁** `tests/arch_controller_layers.rs`（黑名单 + 白名单双判）。`graph` / `operator` 也不得反向命名 `controller` |
| graph（**第 3 层**） | 第 0–2 层全部（common / tools / models / store / `sys_operation` / `plugin` / session / context / memory）；**不得**命名第 3 层及以上——同层 `controller` / `operator`、`workflow`、第 4 层带（duplexagent / single_agent / `agents` / multi_agent）、`a2a` / `runner` / `remote_agent_access` / `global_(tool\|resource\|model)_registry` / `multi_agent_bridge` / `jiuwen_`；**门禁** `tests/arch_graph_independence.rs`。graph **只被 `workflow` 消费**（第 4 层 → 第 3 层），不被第 2 层及以下引用 |
| operator（**第 3 层**） | 第 0–2 层全部；**不得**命名同层 `controller` / `graph`、第 4 层及以上、旁路端口、`jiuwen_`。被第 4 层 `single_agent` 消费（`ability.rs` 的工具执行面）。与 `controller` / `graph` 平行互不引用 |
| remote_agent_access | `a2a/client` + `a2a/common` 的共用面（§2 规则二清单；`a2a/server` 禁）；**不得**命名第 4 层及以上（不回指 `duplexagent`——末段 flush hook 走依赖倒置）。**消费方只有两个**（§2 规则二）：`duplexagent`（两半都取）与 `runner/server_adapter`（只取 `dmq` 半边）；**`single_agent` 零命名**。另见 §3 的 `duplexagent` 三文件成文例外 |
| duplexagent / single_agent | 第 2、3 层全部 + `remote_agent_access`（**仅 `duplexagent`**）+ `global_resource_registry`（工具视图）+ **带内** `single_agent`（§3）；**反向 `single_agent → duplexagent` 不得存在**（§6 断言十六）；与第 3 层 `controller` 另有**成对例外**（§3）；`duplexagent` 的三个远程 A2A 文件另可直连 `a2a/client` + `a2a/common`（§3；其余文件仍受断言三约束） |
| multi_agent（**第 4 层**，2026-10-04 已落地） | 第 2、3 层全部 + common + **带内 `single_agent`**（§3）+ `global_resource_registry` / `multi_agent_bridge` 两个端口（§3）；**不得** `use crate::duplexagent` / `crate::runner::`（断言见方案 §3.3） |
| a2a/server / runner | 第 2–4 层全部（经规则二旁路访问 `a2a/client`）；runner 另按规则四消费 `global_resource_registry`、按规则四之二消费 `multi_agent_bridge` |
| global_resource_registry | **合法依赖逐项列明**：`common`（`TagMatchStrategy`）+ 工具视图类型 `tools::Tool` + 模型视图类型 `models::model::Model` + **`single_agent` 三型** `AgentCard` / `BaseAgent` / `AgentFactory`（白名单在 `arch_multi_agent_layers.rs`）+ 测试内 `session` 类型（§5 在案）；其余第 2 层及以上**一律禁名**（断言四 + 门禁）。**已零 `crate::runner`**；旧路径为 re-export 别名。**A 类读端口族**：三视图同一份 `ResourceMgr`；合法消费方：agent 编排层 + runner + workflow/components 的模型视图 |
| multi_agent_bridge | —（**B 类端口**：`TeamAgentExecutor` 跑 agent + `TeamEvents` 触发回调；只命名 `common` / `session` 类型，**无 `single_agent` 例外**）。安装自 `Runner::global()`，未安装 = `None`。runner 侧实现在 `runner/agent_team_bridge.rs`（规则四之二） |
| workflow（**第 4 层**） | **第 0–2 层全部** + `graph`（第 3 层，下行）+ `global_resource_registry` 的**模型视图**（合法消费方）；**仅 `components/` 子目录**可依赖 `single_agent`（§3 组件级豁免；engine / 门面 / base / config 不得引用——断言八即其边界） |
| a2a/client | 仅下层（不得指向第 4 层及以上，含 `a2a/server`） |

**禁止方向（速记）**：任何模块不得依赖比自己"高"的层；`a2a/*`、`runner`、`duplexagent`、
`single_agent`、`agents`、`controller`、`graph`、`operator`、`workflow` 不得出现在
`tools` / `models` / `store` / `sys_operation` / `plugin` / `session` / `context` / `memory`
的 `use` 路径里；`a2a/client` 不得反向引用 `a2a/server` 或 agent 编排层。
**第 3 层的 `controller` / `graph` / `operator` 三者平行互不引用。**

**同层口径**：
- 第 2 层组内 `session` / `context` / `memory` **互不引用**——**唯一例外**：单向 `context → session`
  已收编合法（§3）；
- 第 1 层组内除 `models → tools::tool_info::{ToolInfo, McpToolInfo}`（§3）与 `store → models`、
  `session → models` 两类基建面引用（§3）外，其余互引**仍按违例报**；
- 第 1 层与第 2 层之间：`session` / `context` / `memory` 可用**第 1 层全部**，反向禁止；
  其中 `session → store` 是唯一被点名的显式跨层边（§3）；
- 第 3 层与第 4 层之间：**唯一双向边是 `controller ↔ single_agent`**（§3，门禁
  `tests/arch_controller_layers.rs`）；其余一律单向下行。

## §5 在案口径（过线标准：生产代码零违例）

测试代码违例必须在本文显式记录。当前在案：

| # | 在案项 | 位置 | 口径 |
|---|---|---|---|
| 1 | `store → session` ×12 | `store/checkpoint/{mod,inmemory,persistence}.rs` 的 `#[cfg(test)]` 段 | test-gated；门禁 `arch_store_layers.rs` 在首个 `#[cfg(test)]` 处停止扫描，故"生产零"**可机器验** |
| 2 | `session → graph` ×3 | `session/node_session_api.rs`、`session/tracer/handlers.rs`、`session/tracer/workflow_utils.rs`（皆 `#[cfg(test)]` 内 `use crate::graph::GraphInterrupt`） | test-gated，维持"生产零"（该型已归 `session/interrupt.rs`，path 可随手换成 `crate::session::interrupt::…`，非必须） |
| 3 | `global_resource_registry → runner` ×1 | `global_resource_registry.rs` 的 `#[cfg(test)]` 段（端口自身用例的替身构造） | test-gated，生产零 |
| 4 | `models → duplexagent` ×1 | `models/model_call_id_context.rs` 的 `#[cfg(test)]` 段（`use crate::duplexagent::schema::react_round_context as rrc`） | 历史违例 #1 修完后新增的 test-gated 共入回归引用（见收紧文档 §5.1 实施备注），按"生产零"在案 |
| 5 | doc-only 边（非代码依赖，随手可清） | `common/security.rs`（doc 链接 `crate::a2a::http`）；`context/session_history_loader.rs`（doc 提及 `crate::duplexagent::react`）；`session/stream_actor_lifecycle.rs`、`session/interrupt.rs`（设计说明提及 `crate::graph`）；`graph/hooks.rs`（说明 hook 的安装方）；`session → workflow` 与 `graph → workflow` 的散文残留 | 门禁与 skill 均不看注释行，**不入违例** |

**历史违例（2026-09-30 核查时点的 #1–#13）已全部处置关单**——逐条过程见
《jiuwen-core-models-tools-session-store依赖收紧-方案与计划》§3/§5 与 `git log`。

## §6 机器可验断言（评审 / CI 可复跑）

> **两种口径**：本节 grep 是**粗口径**——不剥注释、不在 `#[cfg(test)]` 处截断，故会命中散文；
> **权威口径是配套机器门禁**（`tests/arch_*.rs`：剥注释 + 首个 `#[cfg(test)]` 截断 + 扫描面自检），
> 两者结论不一致时**以门禁为准**。skill `openjiuwen-core-rule-check/check.sh` 取折中：剥掉行首
> `//` 但不截断 `#[cfg(test)]`（保留 TEST 计数）。
>
> **当前基线**：各断言在**除名 / 白名单判定之后**生产零命中；测试命中见 §5 在案表。

```bash
cd ~/code/jiuwen-core/crates/core/src

# 断言一：第 1 层不依赖第 2 层及以上（生产口径）
# 注：不覆盖**同层互引**（models → tools::tool_info 收编边、sys_operation / plugin 与三兄弟之间的
#     互引），那由 §4 同层口径与 §3 注记判定。黑名单含 memory 与 multi_agent_bridge。
grep -rnE "crate::(session|context|controller|graph|operator|workflow|single_agent|duplexagent|runner|a2a|remote_agent_access|global_(tool|resource)_registry|multi_agent_bridge|memory)" \
    models models.rs tools tools.rs store store.rs sys_operation plugin

# 断言二：第 2 层不依赖第 3 层及以上（controller / graph / operator 属第 3 层）
# 第 2 层可用第 1 层全部，故 context → sys_operation 不入本断言。
grep -rnE "crate::(controller|graph|operator|workflow|single_agent|duplexagent|runner|a2a|remote_agent_access|global_(tool|resource)_registry)" \
    session context

# 断言三：agent 编排层不直连 a2a（经 remote_agent_access，规则二）
# 例外为**文件级**（§3 注记）：duplexagent 的三个 Java 镜像文件除名后，剩余命中即违例。
grep -rnE "crate::a2a" duplexagent single_agent | grep -v \
    -e 'duplexagent/remote_a2a_stream_bridge.rs' \
    -e 'duplexagent/delegation/remote_a2a_progress_event_parser.rs' \
    -e 'duplexagent/delegation/remote_agent_delegation_rail.rs'

# 断言三·边界：例外文件只许 client 面（`a2a::client::*` / `a2a::common::*` / `a2a/mod.rs` 里 client
# 型的顶层别名，如 `crate::a2a::{A2aClient, A2aClientConfig}`）——命中服务端面即违例（期望零命中；
# `a2a::http` 是 `pub use client::http`，属 client 面）。
grep -rnE "crate::a2a::(server|server_message_convert_util)" \
    duplexagent/remote_a2a_stream_bridge.rs \
    duplexagent/delegation/remote_a2a_progress_event_parser.rs \
    duplexagent/delegation/remote_agent_delegation_rail.rs

# 断言四：session/基建层不得读进程级端口（规则三/四；runner 与 agent 编排层为合法消费方）
grep -rnE "crate::global_(tool|resource)_registry|crate::multi_agent_bridge" \
    session context models models.rs tools tools.rs store store.rs sys_operation plugin

# 断言五：a2a/client 不得反向引用 a2a/server 或上层
grep -rnE "crate::a2a::server|crate::(runner|duplexagent|single_agent|session)" a2a/client

# 断言八：workflow 的 components 之外不得引用 agent 编排层
# （§3 的组件级豁免仅限 workflow/components/；本断言即其边界）
grep -rnE "crate::(single_agent|agents)" workflow | grep -v "^workflow/components/"

# 断言九：第 4 层带内边不得反向外溢
# （§3 注记第 1 行：multi_agent 可 → single_agent，但 single_agent/duplexagent 不得 → multi_agent；
#   multi_agent 也不得横向 → duplexagent。multi_agent 已于 2026-10-04 落地，本断言即其落地后的边界。
#   当前状态（2026-10-12 实测）：**门禁口径**（`tests/arch_multi_agent_layers.rs`，剥注释 + 截断
#   #[cfg(test)]）两条**均零命中**；**本粗口径 grep** 第二条第 5 命中全是 `//!` doc 散文
#   （communicable_agent.rs:33 / hierarchical_msgbus/mod.rs:28 / team.rs:53 /
#   supervisor_agent.rs:72 / hierarchical_team.rs:67），不入违例。）
grep -rnE "crate::multi_agent" single_agent duplexagent
grep -rnE "crate::duplexagent" multi_agent

# 断言十：第 2 层 memory 不得依赖第 3 层及以上（黑名单口径）
# 与机器门禁 arch_memory_layers.rs 的黑名单逐项一致（含 graph 与 agents）。
grep -rnE "crate::(session|context|controller|graph|workflow|single_agent|agents|duplexagent|multi_agent|runner|a2a|remote_agent_access|global_(tool|resource)_registry|multi_agent_bridge)" \
    memory memory.rs

# 断言十一：memory 不得依赖 harness crate（core → harness 成环，禁止）
grep -rnE "openjiuwen[_-]harness" memory memory.rs
grep -nE "openjiuwen-harness" ../Cargo.toml    # 期望：零命中

# 断言十四：graph 不得依赖第 3 层及以上（机器门禁 tests/arch_graph_independence.rs）
# sys_operation / plugin 属第 1 层（下行合法），**有意不列**。
grep -rnE "crate::(controller|operator|workflow|duplexagent|single_agent|agents|multi_agent|a2a|runner|remote_agent_access|global_(tool|resource|model)_registry|multi_agent_bridge|jiuwen_)" \
    graph graph.rs

# 断言十五：controller 不得依赖同层(graph/operator)与第 4 层及以上
# **唯一例外**是 §3 成对边四型。机器门禁 tests/arch_controller_layers.rs（白名单逐行判定）。
grep -rnE "crate::(graph|operator|duplexagent|multi_agent|workflow|agents|a2a|runner|remote_agent_access|global_(tool|resource|model)_registry|multi_agent_bridge|jiuwen_)" \
    controller
grep -rnE "crate::single_agent" controller \
    | grep -vE "BaseAbilityManager|AgentCard|ReActAgent|ReActAgentConfig"

# 断言十六：single_agent 不得命名 duplexagent
# 例外为文件级：`single_agent/rail/mod.rs` 整文件除名——其中的 AgentRef::as_duplex_host_agent
# 及其 override 随 `duplex_agent` feature 门控（`#[cfg(feature = "duplex_agent")]`），本层粗口径
# grep 不剥 cfg。已知粗糙面：该文件内其余位置若出现 `crate::duplexagent` 亦不会被拦（留白——
# P5 已把 `pub mod duplexagent;` 整模块门控，本文件的两处命中随之消失；cfg 感知门禁仍待需要时再做）。
grep -rn 'crate::duplexagent' single_agent | grep -v -e 'single_agent/rail/mod.rs'

# 断言十七：single_agent 不得命名 remote_agent_access
# §2 规则二把该栈的消费方收窄为两个（`duplexagent` 与 `runner/server_adapter`）；`single_agent`
# 实测零命名并已从规则二关系图移出。形状同断言十六：文件级除名（当前为空集）。
# 与断言三一起读：single_agent 对 a2a 面**零接触**（断言三禁其直连，本断言断掉经旁路）；
# 日后要接入须先补 §2 规则二（§7.3 规则先行）。
grep -rn 'crate::remote_agent_access' single_agent agents.rs

# 断言十八：~~团队编排 crate 的单向依赖~~ —— 2026-11-01 撤销（规则五随迁出作废）。
# 编排 crate 已移至 jiuwen-swarm/crates/agent-teams，本仓不再有该断言；
# 新门禁：cargo test -p jiuwenswarm-agent-teams --test arch_dependency_direction
```

门禁 `tests/arch_controller_layers.rs`（controller 层界，黑名单 + **白名单逐行判定**）与
`tests/arch_multi_agent_layers.rs::ports_must_not_depend_on_upper_layers`（端口自身上行）另覆盖
"断言六 / 断言七"两条口径，`check.sh` 里有对应条目。

## §7 修改流程约束

1. **任何代码修改**在 review 时对照 §4 速查表：新增的 `use` 路径若从下层指向上层，**一律拒绝**。
2. **新的跨层依赖诉求**（含把类型 / trait 搬家）：先判断归属——"**主题跟接口表达，归属跟机制走**"；
   类型被谁消费、机制在谁那里，决定它落在哪层。
3. **规则未覆盖的模块**之间新增依赖时，**先在本文件补规则条目，再动代码**——规则先行，代码随后。
4. 修复 §5 在案项时，同步更新本表与《…依赖收紧-方案与计划》。
5. **feature 拓扑必须与 §1 层图同向**；二级 feature 只准同模块内单向。
   **可复跑核查**（2026-10-14 P8 落地）：`scripts/ci/feature-matrix.sh`（组合矩阵 +
   `full` 覆盖断言）与 `scripts/ci/feature-gate-l0.sh`（L0 依赖图 / 体积 / RSS / tiktoken
   单例四项）；口径与预算见《jiuwen-core-feature切分-方案与计划》§7.2 / §7.3 / §8-4。

## §8 模块归类与范围外

已归类模块的层位见 §1、依赖见 §4、门禁见 §6。**已归类者不再适用本节"先补规则再动代码"的约束。**

| 模块 | 备注 |
|---|---|
| `graph` / `workflow` / `operator` / `sys_operation` / `plugin` | **已归类**（层位见 §1 表；定层依据见 `git log` 与 hupii_docs 的对应分析文档） |
| `workflow/components/` 子面 | 归 `workflow` 自身，**不单列层位**；含 `→ single_agent` 的组件级豁免（§3） |
| `agents`（门面文件） | `single_agent` 的公开门面（`pub mod agents;`），**层位随 `single_agent` 定第 4 层**；已进入 store / memory / graph 三件门禁的黑名单（`crate::agents`）与断言八 / 十的口径 |
| `models.rs` / `tools.rs` / `store.rs` | 与同名目录共同构成模块根（2018 布局），按所属模块归类，**非独立模块** |
| ~~`openjiuwen-agent-teams`~~ | **已迁出**（2026-11-01，至 `jiuwen-swarm/crates/agent-teams`），本仓不再归类 |

**范围外**（`jiuwen-` 前缀，暂不约束、暂不归类，**不读不写**）：`jiuwen-a2x`、`jiuwen-adf`、
`jiuwen-awareness`、`jiuwen-context`、`jiuwen-memory`、`jiuwen-model-router`。

> 注意区分：`crate::memory`（**第 2 层，受本规则约束**）与 `src/jiuwen-memory`
> （**范围外**外部代码仓）是两个模块、无任何关系。
