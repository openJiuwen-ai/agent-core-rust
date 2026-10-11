# jiuwen-core · openjiuwen-core crate 结构规则（依赖分层约束）

> **权威本**（`jiuwen-core/.claude/rules/`，2026-10-08 起）：分层规则的**唯一权威**——
> 随代码评审、随仓库分发，**修订在此进行**。`~/code/hupii_docs/jiuwen-core-openjiuwen-core-structure-rules.md`
> 是**归档副本**（供文档检索用，勿在其中单独演进）；此处改完再整份拷一份过去，保持镜像。

> 制定日期：2026-09-30 ｜ 最近修订：**2026-10-11**（**规则二第二轮**：`remote_agent_access`
> 的消费方**收窄为两个**——`duplexagent`（两半都取）与 `runner/server_adapter`（只取 `dmq`
> 半边）；原写的 `{duplexagent, single_agent}` 里 **`single_agent` 是把允许方向写成了现存边**
> （实测零命名）、**`runner` 被漏记**，两处一并更正；新增**断言十七**（落
> `tests/arch_multi_agent_layers.rs`，门禁仍五件）——§2 规则二注 / §4 两行 / §6）
> ｜ 前次 2026-10-08（**第二轮**：`operator` 定**第 3 层**、`sys_operation` / `plugin` 定**第 1 层**；`#8` / `#9` / `#10` 三条存量边**全部收编**（`models → tools::ToolInfo`、`controller ↔ single_agent` 成对例外、`duplexagent` 三个 Java 镜像文件的远程 A2A 面），并新增门禁 `tests/arch_controller_layers.rs`——§1/§2/§3/§4/§5/§6/§8。同日稍早：**`graph` 定为第 3 层、`workflow` 定为第 4 层**——graph-store 面下沉 + β 倒置后 `store → graph` / `session → graph` 两条上行边**生产归零**，graph 门禁由"仅守 workflow"扩为"不得依赖第 3 层及以上"（依据《jiuwen-core-graph-workflow层位判定-分析》§5.4）。前次 2026-10-05 `store` 定为存储基座）
> 适用范围：**openjiuwen-core/src 下非 `jiuwen-` 前缀的模块**。`jiuwen-a2x` /
> `jiuwen-adf` / `jiuwen-awareness` / `jiuwen-context` / `jiuwen-memory` /
> `jiuwen-model-router` 六个目录暂不在约束范围内（2026-09-30 拍板：先不处理；
> `jiuwen-model-router` 为 2026-10-03 补录——此前遗漏未列）；规则一中的 `memory`
> 层位**已由 `src/memory` 承接**（2026-10-04，见《jiuwen-core-memory-rust化-方案与计划》），
> 不再是"待生效"；`src/jiuwen-memory` 目录仍属**范围外**外部代码仓（不读不写）。
> 效力：**约束性规则**——此后适用范围内模块的所有代码修改（新增 / 重构 /
> 搬移 / 改签名）都不得违反本文 §2 的依赖方向；出现规则未覆盖的模块或新
> 依赖诉求时，先补充本规则再动代码。
> 配套核查：《jiuwen-core-models-tools-session-store依赖收紧-方案与计划》
> （当前代码与本文规则的差异清单见 §5）。
> **口径换算**：下文出现的 `context` 即**当前 `crate::context`**（2026-10-08 改名
> `c1d2e1c`：目录 `context_engine/` → `context/`、`engine.rs` → `context_engine.rs`、
> `context.rs` → `model_context.rs`、`mod.rs` 并入 `context.rs` 门面）。旧名
> `crate::context_engine` 已无代码残留（改名后 `grep -rn "crate::context_engine" src/`
> 零命中），§6 各断言的目录参数与路径名均已按新名书写。

## §1 分层总图

```
第5层  入口与协议端点     a2a/server, runner
              │
第4层  agent 编排/流程编排  duplexagent, single_agent, multi_agent★, workflow◆
              │
第3层  编排控制与执行内核   controller, graph◇, operator◇◇
              │
第2层  会话与领域状态     session, context, memory※
              │
第1层  基建（领域数据与存储） tools, models, store, sys_operation†, plugin‡
              │
第0层  基础原语          common
```

※ `memory` 为规则一的层位，**已由 `src/memory` 承接**（2026-10-04，D4）——本节及
其下各条对 `crate::memory` **即时生效**。注意区分：`src/jiuwen-memory` 目录仍是**范围外**
的外部代码仓（不读不写），与 `crate::memory` 无关。

★ `multi_agent` **尚未落地**（方案见《jiuwen-core-multiagent-方案与计划》），
层位与依赖先按本文生效——规则先行，代码随后（§7.3）。

◇ `graph` 为**第 3 层**（2026-10-08 拍板，《jiuwen-core-graph-workflow层位判定-分析》
§5.4）：图引擎的接口面与执行内核（Pregel 图、vertex、stream_actor、图侧
checkpoint 面），与 `controller` **同层且互不引用**（实测两向零命中）。定第 3 层
的依据是**边的方向**，不是"零依赖"：现存边 `graph → session`（第 2 层，执行业务面；
生产 22 处）与 `workflow → graph`（第 4 层 → 第 3 层；生产 55 处）都是**下行**；
而此前被 §3 注记放行的两条**上行**边——`store → graph`（随 graph-store 面下沉
`store::checkpoint`）与 `session → graph`（随 β 倒置：会话只持窄生命周期端口
`StreamActorLifecycle`，宽 `ActorManager` 改由 `compile`/`Vertex::init` 编译期注入）
——已**生产归零**。配套门禁 `tests/arch_graph_independence.rs`（原文只守
`workflow` 一条边，2026-10-08 扩为整条层界）。

◆ `workflow` 为**第 4 层**（同日一并定层）：流程编排与 `controller`/**`graph`** 之上、
与 agent 编排带**平行**（不在带内，故不适用带内互引豁免）。方向依据：`workflow →
graph`（下行，§4 行）、`workflow → single_agent` 仅限 `components/` 子目录（§3 注记），
且 `single_agent` 从不命名 `crate::workflow`。`components/` 子面归 `workflow` 自身，
不单列层位。

◇◇ `operator` 为**第 3 层**（2026-10-08 第二轮第 6 项）：原子执行与优化单元
（上游 `com.openjiuwen.core.operator` 的 Rust 承接），由 agent / runner 层编排
（模块头自述）。定层依据仍是**边的方向**——出边只有 `common`（11）/ `models`（8）/
`tools`（4）/ `session`（7），最高到第 2 层；消费方只有第 4 层 `single_agent`
（`ability.rs:10` 取 `tool_call` 面，生产 1 处）。与 `controller` / `graph` 同层且
**互不引用**（实测两向零命中）。

† `sys_operation` 为**第 1 层**（同日定层）：系统操作卡片与本地执行运行时
（上游 `com.openjiuwen.core.sysop` 的 Rust 承接；`SysOperationCard` 承
`common::schema::BaseCard`），出边只有 `common`（生产 2，实测干净基座）。消费方是
第 2 层 `context`（生产 2）与第 5 层 `runner`（生产 2），皆为下行——定基建层后
两条边自动合法。

‡ `plugin` 为**第 1 层**（同日定层；口径是"**保留并定层**"，不删）：宿主侧动态库
插件管理器 + 插件 ABI（9 文件 / 1,393 行），**实测零 crate 内出边、全 crate 零消费方**
（`lib.rs:47` 已 `pub mod plugin;`）。其扩展点是**自上镜像**的（自持
`ContextEngineVTable` / `ToolSearchVTable` / `ModelPolicySnapshot` 三套 ABI 类型，
不命名 `crate::context` / `crate::tools` / `crate::models`），故定在基建层不产生
任何上行边；日后若要它命名第 1 层同层模块，须先补规则（§7.3）。

☆ `store` 为**存储基座**（2026-10-05，《jiuwen-core-存储血统与命名对照》W 批
D1/D2）：存储**面**（trait + 值类型）与**默认实现**同层分文件存放，一面一目录
（`<面>/mod.rs` 放面，`<面>/<实现>.rs` 放实现）。当前七面：KV / DB / Message /
Vector / MemoryIndex / Embedding / Reranker，另有 `checkpoint`（会话检查点）。
`memory` 的图谱面 `GraphStore` 按已录归属留在 `memory/graph/`（W 批 D3，特例
非例外）。方向约束见 §4 与 §3 注记的新增行。

依赖只允许**自上而下**（上层 → 下层）；**同层之间无依赖**，但**§3 注记列举的
同层/同带特例除外**：

- **第 4 层（agent 编排）视为一个带**：`duplexagent` / `single_agent` /
  `multi_agent` **带内互引合法**，但**尽量少相互引用**，后续重构将逐步消灭
  （2026-10-03 五次拍板；依据见 §3 注记的第一条带内边）。**`workflow` 与该带
  平行、不在带内**（2026-10-08 定层）——`workflow → duplexagent` / `multi_agent`
  属跨模块**同层**边，不在豁免范围内（实测零命中）。
- **基建内部单向边**（第 1 层内）：`models → tools::tool_info::{ToolInfo, McpToolInfo}`
  已于 2026-10-08 **收编**（§3 注记 + §5 #8）；第 1 层其余互引仍按违例报。
- **成对例外**：`controller ↔ single_agent`（第 3 层 ↔ 第 4 层，2026-10-08 收编，
  §3 注记 + §5 #9）——唯一一处双向跨层边，依据是上游 Java 包结构强制的类型环；
  门禁 `tests/arch_controller_layers.rs`（`single_agent` 侧白名单四型）。

## §2 规则原文（四条）

**规则一（主干分层）**

```
{a2a/server, runner}
    --> {duplexagent, single_agent} --> controller
        --> {session, context, memory}
            --> {tools, models, store}
                --> common
```

（第 3 层为 `{controller, graph, operator}` 三个**平行**模块，`workflow` 为第 4 层、
与 agent 编排带平行——四者都不在这条主链上，也不相互引用；它们的出边一律下行，
见 §4 对应行。graph 的上行边已随 2026-10-08 两步归零，见 §1 的 ◇ 脚注。
`controller` 与第 4 层 `single_agent` 之间有一条**成对边**，是全局唯一例外——
Java 包结构强制的类型环，见 §3 注记与 §1 的成对例外条目。）

即：a2a/server 与 runner 是最顶层消费方；duplexagent / single_agent 依赖
编排控制；controller（任务执行与调度面）依赖会话域；session /
context / memory 依赖基建；tools / models / store 只依赖 common
（+ 各自既定拍板，见 §3 注记）。

**规则二（远程访问旁路）**

```
{duplexagent}、runner/server_adapter --> remote_agent_access --> a2a/client
```

即：agent 编排层不直接 import a2a/client，一律经 remote_agent_access；
remote_agent_access 允许消费 `a2a/client` 与 `a2a/common` 的共用面（实测：
`a2a::client::LfA2aClient`、`a2a::common::{a2a_json_trace_log, a2a_timing_log}`、
`a2a::{client_stream, event_merger, spec_mapper, transformer, A2aClient, A2aClientConfig, DEFAULT_TIMEOUT}`），
`a2a/server` 不在其中。
推论：**a2a 模块被此规则拆为两个定位**——`a2a/server` 属第 5 层（入口），
`a2a/client`（连同 `a2a/common`）属被旁路消费的下沉接口面（不得反向依赖第 4 层
及以上）。**成文例外**（2026-10-08 收编，§5 #10）：`duplexagent` 的三个远程 A2A
实现文件可直连同一组面——上游 Java 把 `RemoteA2aStreamBridge` /
`RemoteA2aProgressEventParser` / `RemoteAgentDelegationRail` 三个类放在
`com.openjiuwen.core.duplexagent` 包内，端口消不掉这层类型依赖。名单与边界见 §3 注记。

> **消费方收窄（2026-10-11，本条第二轮修订）**：`remote_agent_access` 的 crate 内
> 消费方**实测只有两个**——
> **① `duplexagent`**：`ability/remote_a2a_tool_executor.rs:36`、
> `remote_a2a_stream_bridge.rs:85,86,90`（**两半都取**：既用 A2A 半边也经
> `set_final_output_flush_hook`）；
> **② `runner/server_adapter`**：`mq_server_adapter.rs:37-39,327`、
> `mq_message_utils.rs:12`、`message_task.rs:9`（**只取 `dmq` 半边**、零 `crate::a2a`）。
>
> 本文原在此图与 §4 速查表写 `{duplexagent, single_agent}`，**`single_agent` 实测零命名**
> （`grep -rn 'crate::remote_agent_access' src/single_agent src/agents.rs` = 0）——
> 那是把**允许方向写成了现存边**，本轮更正；**`runner` 则被整句漏掉**，本轮补入。
> 两条都在本轮同步进 §4 速查表，并由 §6 **断言十七**（落在 `tests/arch_multi_agent_layers.rs`）
> 机器守住。
>
> **推论（须一起读）**：`single_agent` 因此对 a2a 面**零接触**——断言三仍禁其直连
> `crate::a2a`，本条又不再给它经旁路的路。按 §7.3「规则先行」，`single_agent` 日后
> 若确需远程访问，**先在本条补规则、再动代码**（这也与它远程 A2A 能力已随
> `duplex` feature 门控的思路一致）。

**规则三（进程级 ResourceMgr 视图族端口）**

```
{duplexagent, single_agent, multi_agent} --> global_resource_registry
```

即：`global_resource_registry` 是进程级**读端口族**——`tools` / `models` /
`agents` 三个视图取景自**同一个 `ResourceMgr`**（安装自 `Runner::global()`，
单次 `init` 装三槽）。agent 编排层（含 `multi_agent`）消费它——`multi_agent`
另有 agent 视图的写路径（`add_agent`）与工具视图的 tag 写
（`add_tool_with_tag`，handoff 容器注入 `HandoffTool`）；session / 基建层
不得引用。

> 旧名 `global_tool_registry` / `global_model_registry` 自 2026-10-03（multi_agent
> 批次 M02）起为该文件两个视图的 **re-export 别名**，路径不变、语义不变。

**规则四（runner 消费视图族端口）**

```
runner --> global_resource_registry
```

即：入口层 runner 也是视图族端口的合法消费方，与规则三的 agent
编排层并列；安装点本就在 `Runner::global()`。session / 基建层仍然不得
引用（§6 断言四口径不变）。反向（端口 → runner）也**不再存在**：M02 把
`init` 对背靠对象泛型化，端口文件已零 `crate::runner`（§5 #11 已处置）。

**规则四之二（B 类端口 `multi_agent_bridge`，2026-10-04 M03）**

```
{multi_agent} --> multi_agent_bridge
runner        --> multi_agent_bridge
```

即：A 类解决「注册表」（注册/解析 agent、挂工具，全部落在 `ResourceMgr`
上），B 类解决剩下两件**不落在 `ResourceMgr` 上**的 runner 运行时单例能力——
路由消息要真的跑 agent（`TeamAgentExecutor`）、收到 P2P/Pub-Sub 要触发回调
（`TeamEvents`）。分工判据仍是 §3.2 的那句话：**背靠运行时单例的走端口**。
安装点同 A 类（`Runner::global()` 的 `get_or_init`，`OnceLock` 幂等）；
未安装一律 `None`（「没起 runner」是合法状态）。本端口**无 `single_agent`
例外**（它只命名 `session::Session`），runner 侧两个 `impl` 落在
`runner/agent_team_bridge.rs`。反向（端口 → runner）不存在。

## §3 规则注记（既有拍板的合法边）

以下边不在四条规则的字面内，但已经过评审拍板为合法，视同规则的一部分：

| 边 | 拍板出处 |
|---|---|
| **第 4 层带内边**：`duplexagent → single_agent`、`multi_agent → single_agent` | **第 4 层（`duplexagent` / `single_agent` / `multi_agent`）视为一个带，带内互引合法**。依据「**端口消不掉类型依赖**」——编排方**自建/包装** agent 实例（`ContainerAgent` 包 `BaseAgent`；`SupervisorAgent` 承 `ReActAgent`；`AgentFactory = Arc<dyn Fn() -> Box<dyn BaseAgent>>`；`ResourceMgr` agent 槽持 `AgentCard`），非经注册表取实例，与下方 `workflow/components → single_agent` 同型。`duplexagent → single_agent` 是**既存事实**（20+ 文件：`duplex_react_agent.rs:58-63`、`duplex_ability_manager.rs`、`agent_registry.rs:21-22` 等），此前既未申报也未计入 §5 违例，本次一并收编；`multi_agent → single_agent` 属《jiuwen-core-multiagent-方案与计划》D9。**约束：带内互引尽量少，仅限编排必需的类型面，后续重构逐步消灭**；`multi_agent` 侧不横向再连 `duplexagent`（方案 §3.3 断言 4）。**带边界不外溢**：`duplexagent`/`single_agent` 仍不得引用 `multi_agent`（§6 断言九）（2026-10-03 五次拍板）。**2026-10-10 沿革（E 批 `54a5746`）**：本行原由 §1「带内互引合法」隐式覆盖的**反向**边 `single_agent → duplexagent`（实测 4 处生产 / 3 文件）经复核，其中 **3 处不满足本行自己的判据**——`rail_writeback.rs:17` 的 `InFlightDelegationKeys` 是纯常量放错层、`runtime/react.rs:732` 的 `bind_task_scope` 与 `rail_writeback.rs:56` 的 `current_task_id()` 是**下层反过来借上层的便利包装**——三者都不是「端口消不掉」的真类型依赖，已按「常量下沉 `common` + 本层自持包装」消除；仅剩 `rail/mod.rs:207` 的 `AgentRef::as_duplex_host_agent`（Java `instanceof` 双向环的一半，真类型依赖）保留，随 `duplex` feature 门控。**判据收窄**：本行的「端口消不掉类型依赖」此后**按字面执行**——纯常量与便利包装一律走下沉或本层自持，**不得**再援引本行 |
| ~~`store → graph`、`session → graph`~~ | **2026-10-08 作废**（本表原第 2 行）：graph 定为第 3 层后，第 1/2 层不得上行。两处已**生产归零**——`store` 侧随 graph-store 面下沉 `store::checkpoint`（步 2 `1a17583`），`session` 侧随 β 倒置（会话只持窄端口 `StreamActorLifecycle`，宽 `ActorManager` 改为编译期注入，步 3 `34d8bac`）。原注记"graph 是零依赖接口面下沉"的判断亦随之过时：graph 现存出边 `graph → session`（生产 22）/ `graph → store`（3）/ `graph → common`（25），它不是零依赖契约面，而是第 3 层的执行内核（§1 ◇）。 |
| `context → session` ×5（第 2 层组内，**单向**） | **2026-10-08 收编为合法**（第二轮第 5 项，采"收编"而非依赖倒置）。依据「**领域内必绑**」——上下文引擎的执行面就是会话：`context/context_engine.rs:20` 持 `Arc<dyn BaseSession>`（会话自己的 trait），`:256`/`:335` 取 `&Session`、`:363` 与 `context/session_history_loader.rs:11` 取 `&dyn AgentSessionApi`。同层边、**单向、无环**（`session → context` 实测零命中），且消费的是**接口**而非实现。反方案（依赖倒置：让 context 泛型化于会话面）收益为零——`BaseSession` 已属 session，倒置只是把同一 trait 换个持有方式，却要给 `ContextEngine` 加类型参数。**边界**：`context → memory` 不在此豁免内（仍适用 §4 各行），`memory` 侧亦不得反向命名 `crate::context`（断言十） |
| `store → models`、`session → models` 类的基建面引用（实测生产 3 / 1） | models 属基建数据面（BaseMessage 等），《store抽立》§2.2。**2026-10-08 更正**：本行原列的第三例 `tools → models` 实测**零引用**（`tools` 出边只有 `common`，生产 39）——保留其合法性，但不再作为现存边计数 |
| `models → tools::tool_info::{ToolInfo, McpToolInfo}` ×6（**第 1 层组内，单向**） | **2026-10-08 收编为合法**（第二轮第 7 项，§5 #8 关单）。依据「**模型侧必绑工具 schema**」——`ToolInfo` 是送给 LLM 的函数声明（`to_openai_tool()`），六个命中点 `models/model.rs:14`、`models/inference_affinity_model.rs:22` 与四个 `model_clients/*` **全部只引这一个类型**。`ToolInfo` 按上游 Java 归属 `com.openjiuwen.core.foundation.tool.schema`，**留在 `tools`**（同族的 `McpToolInfo` 亦然），故不走"面下沉"；反向 `tools → models` 实测零，此边**不构成环**。**边界**：仅这两个 schema 类型；`crate::tools` 的其他面（`ToolCard` / `Tool` trait / `service_api` / `mcp`）仍不得被 `models` 命名，第 1 层其余互引照 §4 同层口径按违例报 |
| `controller ↔ single_agent`（**第 3 层 ↔ 第 4 层，双向**） | **2026-10-08 收编为成对例外**（第二轮第 7 项，§5 #9 关单）。依据「**上游 Java 包结构强制的类型环**」：`single_agent::agent_card::AgentCard`（Java `singleagent.schema`，`AgentCard extends BaseCard`）与 `AgentResult.status` 命名 `controller::task::TaskStatus`（下行 7 处，本就合法）；反向 `controller` 侧的 `react_task_executor` 就地**自建** `ReActAgent` / `ReActAgentConfig` 并读 `AgentCard` / `BaseAbilityManager`（上行 10 处）——判据与第 4 层带内边同型（编排方自建/包装实例，**端口消不掉类型依赖**），只是因为 Java 把两个包分在相邻两层才表现为跨层双向上行。**边界**：`single_agent` 侧白名单**四型**（`BaseAbilityManager` / `AgentCard` / `ReActAgent` / `ReActAgentConfig`），由门禁 `tests/arch_controller_layers.rs` 逐行判定；`controller` 对 `duplexagent` / `multi_agent` / `workflow` / `runner` / `a2a` / 旁路端口 / 同层 `graph` 与 `operator` 仍**一律禁名**（实测零命中）。**去耦方向（留白，不属本条）**：controller 的原子执行若改用第 3 层 `operator` 面，则四型白名单可逐步收窄 |
| `duplexagent → a2a` ×5 生产（**规则二的成文例外，文件级**） | **2026-10-08 收编**（第二轮第 7 项，§5 #10 关单）：**仅三个文件**可直连 `a2a/client` + `a2a/common`——`duplexagent/remote_a2a_stream_bridge.rs`（`:30` `a2a::common::a2a_map_utils`、`:99` `a2a::client::a2a_client_task_support::set_host_event_forward_hook`）、`duplexagent/delegation/remote_a2a_progress_event_parser.rs:12`（`extract_text_from_parts`）、`duplexagent/delegation/remote_agent_delegation_rail.rs:32-33`（`LfA2aClient`、`a2a::{A2aClient, A2aClientConfig}`）。依据：三者在 Java 侧即 `com.openjiuwen.core.duplexagent` 包内的远程委托实现类，"改经 remote_agent_access"只会给端口加几个 re-export——**只改路径、不改耦合**，反不如成文。**边界**：仅此三文件、仅此两个面（`a2a/server` 仍禁）；`duplexagent` 其余文件照旧受断言三约束（除名后剩余命中即违例）；同族新文件须先补规则 |
| `session → store` | 规则一的第二、三层之间唯一显式跨层边：Session 持检查点句柄、实现 CheckpointSession 数据视图（《store抽立》§3 主案拍板） |
| `workflow/components → single_agent` | **仅限 `workflow/components/` 内的组件**（当前唯一消费方 `components/llm/react/react_executable.rs`，C34.5）：ReAct 门面组件**自建** `ReActAgent`/`AgentCard`/`ReActAgentConfig`，非经注册表取实例，故不适用"背靠运行时单例走端口"判据（端口消不掉类型依赖）。上游本就是 workflow↔single_agent 循环（Python 以函数内延迟 import 打破），Rust 侧单向后**无环**——`single_agent` 从不命名 `crate::workflow`，其 workflow-ability 分支已推迟到 `Runner::run_agent`（按 id，无类型回指）。**`workflow` 的其余部分（`engine` / `workflow.rs` 门面 / `base` / `config`）不得引用 `single_agent`**（2026-10-03 C34.5 拍板） |
| 外部子系统 `retrieval`（**不移植**） | **不引入依赖**：`openjiuwen/core/retrieval`（84 文件 ~13,180 行）**不以 `use` 引用**；组件所需的数据面（config / 结果模型）镜像为本地 struct，行为面收敛为**注入 trait**（配置字段或构造参数持 `Arc<dyn …>`），实现由调用方提供、测试用替身。上游此处本就是被 mock 掉的接缝（`test_knowledge_retrieval_comp.py` patch `create_vector_store`/`OpenAIEmbedding`/`SimpleKnowledgeBase`/`retrieve_multi_kb_with_source` 四个模块级符号），与 `tool_comp` 的「显式注入 Tool」（**已于 C36.1 `b25d756` 落地**）、`global_model_registry`/`global_tool_registry` 端口同谱系（2026-10-03 C35 拍板） |
| 外部子系统 `memory`（**已移植**，2026-10-04 起） | **自 2026-10-04 起不再是"未移植子系统"**：`openjiuwen/core/memory`（104 文件 ~18,233 行，本批裁至 87 文件 / 13,430 行）已按《jiuwen-core-memory-rust化-方案与计划》落入 **`crate::memory`（第 2 层，D4）**，此后受 §2 规则一 / §4 速查表 / §6 断言十/十一 约束。`memory` **内部**沿用注入面许可：其下游未移植的存储 / 检索面（`foundation.store` 七个 ABC、`retrieval` 嵌入）镜像为本地 struct + 注入 trait（上游 `test_workflow_with_memory.py` 自带 `MockMemory(LongTermMemory)`，同谱系）。`workflow/components/resource/long_term_memory.rs` 的 `trait LongTermMemory` 与镜像类型**已下沉** `crate::memory`（D5），workflow 该文件改**薄壳 re-export**，`components/resource/` 对 `memory` **仍零 `use`**（2026-10-04） |
| **存储面归位**（`store` 持面与实现，2026-10-05） | **七个存储面由 `memory/storage/` 上收第 1 层 `store/`**（《jiuwen-core-存储血统与命名对照》W 批 D1/D2），依据 §7.2「**归属跟机制走**」——存储的机制在存储层，故面（trait + 值类型）与其默认实现同层分文件存放。**① `store → reqwest` 不触分层判据**：本判据只约束 **crate 内模块边**，`reqwest` 是外部 crate；第 1 层的 `models` 早已直连 `reqwest`（先例），故 `store/embedding/openai_compatible.rs`、`store/reranker/http.rs` 的网络实现合法。② **`store` 不得命名 `crate::memory`**——断言一黑名单本次补入 `memory`（R4），机器可验。③ `memory` 侧改为消费 `crate::store` 的面，方向 L2→L1 合法（该模块早已在断言十二白名单内）。④ `memory` 图谱面 `GraphStore` **不随归位**，按 Y18 已录归属留在 `memory/graph/`——**特例，非规则例外**。⑤ 归位**不改变**注入策略与 trait 形状（面仍是 trait、仍由调用方注入），变的只是住所与名字（改用上游共同名 `Base*` 系列） |

## §4 合法依赖速查表

| 模块 | 允许依赖（crate 内） |
|---|---|
| common | —（无） |
| tools / models / store（**第 1 层**） | common；`models` 可命名 `tools::tool_info::{ToolInfo, McpToolInfo}`（§3 注记，2026-10-08 收编；实测 6 处）+ 其余基建数据面引用（§3 注记：`store → models` 3 / `session → models` 1）；store 另有测试内 session 引用（§5 现状）；**三者均不得命名 `graph` / `operator`**（第 3 层，2026-10-08 定层——`store → graph` 曾由 §3 注记放行，注记已作废、生产归零）、**不得**命名第 2 层及以上任何模块、**也不得**命名同层 `sys_operation` / `plugin`（同层互引，实测零）；**store 另持存储面与默认实现同层存放**（§3 注记，2026-10-05——面含 KV / DB / Message / Vector / MemoryIndex / Embedding / Reranker 七面 + `checkpoint`；`reqwest` / `rusqlite` 属外部 crate 依赖，不在本表口径内） |
| sys_operation（**2026-10-08 定为第 1 层**） | common（生产 2）；**不得**命名第 2 层及以上、也不得命名同层 `tools` / `models` / `store` / `plugin`（实测出边只有 `common`）。被第 2 层 `context`（生产 2）与第 5 层 `runner`（生产 2）消费，皆下行。`SysOperationCard` 承 `common::schema::BaseCard` |
| plugin（**同日定为第 1 层**，保留不删） | —（**实测零 crate 内出边、全 crate 零消费方**；行为面只经自身 ABI 类型 `ContextEngineVTable` / `ToolSearchVTable` / `ModelPolicySnapshot`）。定层后任何上层可合法消费它；它自身若要命名第 1 层同层模块，须先补规则（§7.3） |
| session / context | 第 1 层全部 + common；**不得命名 `graph`**（2026-10-08 起为第 3 层；β 倒置后 `session → graph` 生产零，会话侧只经 `StreamActorLifecycle` 窄端口被 graph 消费）；**两者之间的单向边 `context → session` 合法**（§3 注记，2026-10-08 收编；反向 `session → context` 仍为零且不允许） |
| memory（**2026-10-04 起生效**，规则一第 2 层） | 第 1 层全部（tools / models / store）+ common；**不得**依赖任何第 3 层及以上（controller / **graph** / workflow / single_agent / duplexagent / multi_agent / runner / a2a / remote_agent_access）或两个端口（global_resource_registry / multi_agent_bridge）——断言十/十三；**不得**依赖 `openjiuwen-harness` crate（断言十一，core→harness 成环禁止，D10 以注入 trait 消解）。与同层 session / context **互不引用**（§2 明文：`memory` 的 `session_id` 只作字符串参数，不命名 `crate::session` 类型）。**七个存储面已上收 `crate::store`（§3 注记，2026-10-05）**——memory 侧改为消费 `crate::store::{db,message,vector,index,embedding,reranker}` 的面，方向 L2→L1 合法。**`graph` 于 2026-10-08 从允许项移除**（graph 定第 3 层，L2 不得上行；实测零命中，门禁 `arch_memory_layers.rs` 的断言十黑名单已补入 `crate::graph`、白名单已移除 `graph`） |
| controller（**第 3 层**） | 第 2 层全部 + common；**不得命名同层 `graph` / `operator`**，也不得命名 `duplexagent` / `multi_agent` / `workflow` / `agents` / `runner` / `a2a` / 旁路端口 / `jiuwen_`（均实测零命中）；**唯一例外**：`single_agent` 侧白名单四型 `BaseAbilityManager` / `AgentCard` / `ReActAgent` / `ReActAgentConfig`（§3 注记的成对例外，2026-10-08，实测上行 10 处）。**门禁** `tests/arch_controller_layers.rs`（源码扫描，黑名单 + 白名单双判）。`graph` / `operator` 也不得反向命名 `controller`（同层互引，各自门禁/断言把守） |
| graph（**2026-10-08 定为第 3 层**） | 第 0–2 层全部（common / tools / models / store / **sys_operation** / **plugin** / session / context / memory；实测出边：`common` 25、`session` 22、`store` 3，后两者零引用）；**不得**命名第 3 层及以上——同层 `controller` / `operator`、`workflow`、第 4 层带（duplexagent / single_agent / **agents** / multi_agent）、`a2a` / `runner` / `remote_agent_access` / `global_(tool\|resource\|model)_registry` / `multi_agent_bridge` / `jiuwen_`；**门禁** `tests/arch_graph_independence.rs`（源码扫描，2026-10-08 由"仅守 workflow"扩为整条层界；同日定层后 `operator` 列入黑名单，`sys_operation` / `plugin` 属第 1 层、下行合法故**有意不列**）。graph 只被 `workflow` 消费（第 4 层 → 第 3 层），不被第 2 层及以下引用 |
| operator（**2026-10-08 定为第 3 层**） | 第 0–2 层（实测出边：`common` 11 / `models` 8 / `session` 7 / `tools` 4）；**不得**命名同层 `controller` / `graph`、第 4 层及以上、旁路端口、`jiuwen_`（均实测零命中）。被第 4 层 `single_agent`（生产 1，`ability.rs` 的工具执行面）消费。与 `controller` / `graph` 平行互不引用 |
| remote_agent_access | a2a/client + a2a/common 的共用面（见 §2 规则二的实测清单；`a2a/server` 禁）；**不得**命名第 4 层及以上（不回指 `duplexagent`——末段 flush hook 走依赖倒置）。**消费方实测只有两个**（2026-10-11 收窄，§2 规则二注）：`duplexagent`（两半都取）与 `runner/server_adapter`（**只取 `dmq` 半边**、零 `crate::a2a`）；**`single_agent` 零命名**（原写"被 `duplexagent` / `single_agent` 消费"是把允许方向写成现存边，已更正，门禁 §6 断言十七）。另见 §3 注记的 duplexagent 三文件成文例外 |
| duplexagent / single_agent | 第 2、3 层全部 + **`remote_agent_access`（**仅 `duplexagent`**——`single_agent` 实测零命名且 2026-10-11 起不再经旁路，见 §2 规则二注与 §6 断言十七）** + global_resource_registry（工具视图）+ **带内** `single_agent`（§3 注记第 1 行的带内边）；**反向 `single_agent → duplexagent` 已于 2026-10-10 消除**（E 批 `54a5746`）——仅余 `AgentRef::as_duplex_host_agent` 一处，随 `duplex` feature 门控（`#[cfg(feature = "duplex")]`，`single_agent/rail/mod.rs:207` 与其唯一 override `duplex_react_agent.rs:1039` 同行；9 个调用点全在 duplexagent 内），由断言十六把守；`single_agent` 与第 3 层 `controller` 另有**成对例外**（§3 注记，2026-10-08）；`duplexagent` 的三个远程 A2A 文件另可直连 `a2a/client` + `a2a/common`（§3 注记，2026-10-08；其余文件仍受断言三约束） |
| multi_agent（**未落地**，方案先行） | 第 2、3 层全部 + common + **带内 `single_agent`**（§3 注记）+ `global_resource_registry` / `multi_agent_bridge` 两个端口（§3 注记）；**不得** `use crate::duplexagent` / `crate::runner::`（断言见方案 §3.3） |
| a2a/server / runner | 第 2–4 层全部（经规则二旁路访问 a2a/client）；runner 另按规则四消费 global_resource_registry |
| global_resource_registry | **合法依赖逐项列明**（2026-10-08 补文字授权，收紧了此前"该行写 —（无）"的缺口）：`common`（`TagMatchStrategy`，生产 1）+ 工具视图类型 `tools::Tool`（生产 1）+ 模型视图类型 `models::model::Model`（生产 1）+ **`single_agent` 三型** `AgentCard` / `BaseAgent` / `AgentFactory`（D9 例外，生产 3，白名单在 `arch_multi_agent_layers.rs`）+ 测试内 `session` 类型（§5 在案，生产 0）；其余第 2 层及以上**一律禁名**（断言四 + 门禁）。**已零 `crate::runner`**（M02 泛型化，§5 #11）；旧路径 `global_tool_registry` / `global_model_registry` 为 re-export 别名。**A 类读端口族**：`tools` / `models` / `agents` 三视图同一份 `ResourceMgr`；被动安装/读取；合法消费方：agent 编排层 + runner + workflow/components 的模型视图 |
| multi_agent_bridge | —（**B 类端口**：`TeamAgentExecutor` 跑 agent + `TeamEvents` 触发 team 回调；只命名 `common` / `session` 类型，**无 `single_agent` 例外**）。安装自 `Runner::global()`，未安装= `None`。runner 侧实现在 `runner/agent_team_bridge.rs`（规则四之二，M03） |
| workflow（**2026-10-08 定为第 4 层**） | 允许依赖**第 0–2 层全部** + `graph`（第 3 层，下行）+ `global_resource_registry` 的**模型视图**（§4 端口行：实测 `global_model_registry` 生产 4 处，属合法消费方）；**仅 `components/` 子目录**可依赖 `single_agent`（§3 注记的组件级豁免；engine / 门面 / base / config 不得引用——断言八即其边界）。实测出边：session 72 / graph 55 / common 51 / models 18 / single_agent 5 / store 4 / global_model_registry 4 / tools 2 / memory 1（全部下行，除 `components/` 的 single_agent 豁免） |
| a2a/client | 仅下层（不得指向第 4 层及以上，含 a2a/server） |

**禁止方向（速记）**：任何模块不得依赖比自己"高"的层；`a2a/*`、`runner`、
`duplexagent`、`single_agent`、`agents`、`controller`、`graph`、`operator`、
`workflow` 不得出现在 tools / models / store / sys_operation / plugin / session /
context / memory 的 `use` 路径里；`a2a/client` 不得反向引用 `a2a/server` 或 agent
编排层。**第 3 层的 `controller` / `graph` / `operator` 三者平行互不引用**
（2026-10-08）。**同层口径**（2026-10-08 改写——原文"基建
三兄弟与 session/context/memory 之间除 `session → store` 外不得互相引用"与表内
各行的"第 1 层全部"冲突，此处以表为准）：

- 第 2 层组内 `session` / `context` / `memory` **互不引用**——**例外**：单向
  `context → session` 已收编合法（§3 注记，2026-10-08）；`memory` 与另两者互不
  引用（断言十/十二把守）；
- 第 1 层组内 `models → tools::tool_info::{ToolInfo, McpToolInfo}` 已收编合法
  （§3 注记，2026-10-08，§5 #8 关单）；`tools` / `models` / `store` / `sys_operation` /
  `plugin` 五者间**其余互引仍按违例报**（实测零命中）；`store → models`、
  `session → models` 两类基建面引用除外（§3 注记）；
- 第 1 层与第 2 层之间：`session` / `context` / `memory` 可用**第 1 层全部**
  （表内各行），反向禁止；其中 `session → store` 是唯一被点名的显式跨层边（§3 注记）；
- 第 3 层与第 4 层之间：**唯一双向边是 `controller ↔ single_agent`**（§3 注记的
  成对例外，2026-10-08，门禁 `tests/arch_controller_layers.rs`）；其余一律单向下行。

## §5 当前代码与规则的差异（已知违例，修复前有效）

详见《jiuwen-core-models-tools-session-store依赖收紧-方案与计划》§3/§5。
核查时点（2026-09-30，`4fd73d4` 之后）的违例清单
（**2026-09-30 实施后：#1/#2/#3/#5/#6 已修，#4/#8 延后实施；同日规则
检查（skill `openjiuwen-core-rule-check`）新增 #9/#10/#11；
2026-10-03 补录 #12（当时漏记的同层边，经拍板转合法）；
2026-10-03 M02 后 #11 已修；2026-10-08 步 1 修 #4，同日第二轮把 #8/#9/#10
三条**全部收编关单**——至此本表**再无未处置的存量违例**（余项皆为 test-gated
或 doc-only 的在案口径）**，下表保留
核查时点原貌）：

| # | 违例边 | 位置 | 修复方向 |
|---|---|---|---|
| 1 | models → duplexagent ×3 | `model_call_id_context.rs`、两个 `model_call_id_aware_*` client | task-scope 三槽（task_id / bg / model_call_id）下沉 common（收紧文档 §5.1）——**已修 2026-09-30** |
| 2 | tools → single_agent ×2 | `tool_card.rs:80,90`（ToolExecutionContext 签名） | ToolExecutionContext 下沉 tools——**已修 2026-09-30** |
| 3 | tools → duplexagent ×2 | `tool_card.rs:125`（AsyncMcpTool 签名）+ doc 注释 | McpTaskToolHandle 数据面下沉 tools，task 编排留 duplexagent（收紧文档 §5.3）——**已修 2026-09-30** |
| 4 | session → workflow ×1 | `stream.rs:6 → :206`（WorkflowChunk trait） | WorkflowChunk trait 迁 session/stream——**已修 2026-10-08**（步 1 `050c9ea`：`WorkflowChunk` 及 `Interrupt`/`GraphInterrupt` 落 `session/stream`，`session → workflow` 生产归零；余 4 处 doc-only，见下） |
| 5 | session → single_agent ×1 | `agent_session.rs:369`（SessionRef impl） | SessionRef trait 迁 session（收紧文档 §5.6）——**已修 2026-09-30** |
| 6 | session → controller（仅 doc） | `stream.rs:74` | 清注释措辞——**已修 2026-09-30** |
| 7 | store → session ×12 | `store/checkpoint/{mod,inmemory,persistence}.rs` 的 `#[cfg(test)]` 段 | test-gated，维持"生产零"口径（§3 拍板记录）。**2026-10-05**：机器门禁 `tests/arch_store_layers.rs` 在首个 `#[cfg(test)]` 处停止扫描，故断言一现在**可机器验"生产零"**；`store.rs` 头一句散文原含 `crate::session` 字面量，W 批已改写（bash 口径同此 12 处，无其余命中） |
| 8 | models → tools ×6 | `models/model.rs:14`、`models/inference_affinity_model.rs:22`、`models/model_clients/{client, function_client, dash_scope_client, inference_affinity_client}.rs`（**全为 `tools::tool_info::ToolInfo`**） | **已收编 2026-10-08**（第二轮第 7 项）：§3 注记把 `tool_info::{ToolInfo, McpToolInfo}` 两型列为合法，`crate::tools` 其余面仍禁名；`ToolInfo` 按 Java `foundation.tool.schema` 归属**留在 `tools`**，故不走面下沉。反向 `tools → models` 实测零，此边不成环 |
| 9 | controller → single_agent ×10 生产 + 1 测试 | `controller_access.rs:30-31`、`base.rs:19-20`、`react_task_executor.rs:16-18`、`task_executor.rs:14`（`:150` 测试）、`task_scheduler.rs:24-25`（BaseAbilityManager / AgentCard / ReActAgent / ReActAgentConfig） | **已收编 2026-10-08**（第二轮第 7 项）：`controller ↔ single_agent` **成对例外**（§3 注记），白名单四型、门禁 `tests/arch_controller_layers.rs`。反向的 `single_agent → controller` 7 处（`controller_agent.rs:9-12,94,96`、`agent_card.rs:18,27`——Java 包结构：`AgentCard`/`AgentResult.status` 用 `controller::task::TaskStatus`）本就是**下行**边、一直合法；两向合起来即 Java 强制的类型环 |
| 10 | duplexagent → a2a 直连 ×5 生产 | `remote_a2a_stream_bridge.rs:30,99`、`delegation/remote_a2a_progress_event_parser.rs:12`、`delegation/remote_agent_delegation_rail.rs:32-33`（绕过 remote_agent_access，断言三；其中 2 处为 `a2a::common` 工具面） | **已收编 2026-10-08**（第二轮第 7 项）：规则二写成**文件级成文例外**——仅这三个 Java 镜像文件可直连 `a2a/client` + `a2a/common`（§3 注记）；"改经 remote_agent_access"只会给端口加 re-export，只改路径不改耦合。断言三相应改为**除名后判其余命中** |
| 11 | global_tool_registry → runner ×1 生产 | `global_tool_registry.rs:17`（`use crate::runner::ResourceMgr`） | 端口模块去 runner 化：安装参数类型下沉或改回调/泛型（2026-09-30 规则检查发现）——**已修 2026-10-03**（M02：`init` 对背靠对象泛型化 `init<M: …>`，文件迁 `global_resource_registry.rs`；`AgentFactory` 定义下沉 `single_agent::base`，`impl … for ResourceMgr` 留在 `runner/resource.rs`，端口文件零 `crate::runner`）。**2026-10-08 复查在案**：余 `#[cfg(test)]` 内 1 处 `use crate::runner::{ResourceMgr, Runner}`（`global_resource_registry.rs:200`，端口自身用例的替身构造），按"生产零"口径不入违例；端口命名的其余 `single_agent` 三型（`AgentCard` / `BaseAgent` / `AgentFactory`）为 D9 例外，白名单在 `arch_multi_agent_layers.rs` |
| 12 | duplexagent → single_agent ×20+ 文件（**同层边**，核查时漏记） | `duplexagent/duplex_react_agent.rs:58-63`、`duplex_ability_manager.rs`、`agent_registry.rs:21-22`、`react/react_loop.rs` 等 | **2026-10-03 五次拍板：第 4 层视为一个带，带内互引合法**（§3 注记）——**不再计违例**；口径由"尽量少 + 逐步收敛"约束（§1） |
| 13 | session → graph **仅测试** ×3（同层边的测试残留） | `session/node_session_api.rs:474`、`session/tracer/handlers.rs:651`、`session/tracer/workflow_utils.rs:490`（皆 `#[cfg(test)]` 段内 `use crate::graph::GraphInterrupt`） | graph 定第 3 层后口径为"生产零"（2026-10-08 步 3）：三处是 `#[cfg(test)]` 段内的类型引用，按 #7 同款"维持生产零"在案。test-gated 引用落在 `GraphInterrupt` 类型上——该型 2026-10-08 步 1 已归 `session/interrupt.rs`，`crate::graph::{GraphInterrupt, Interrupt}` 现为 `graph/error.rs` → `graph/mod.rs:58` 的旧路径 re-export，故三处 path 可随手换成 `crate::session::interrupt::…`（非必须） |

另有 doc-only 边两处（非代码依赖，随手清）：`common/security.rs:62`
（doc 链接 `crate::a2a::http`）、
`context/session_history_loader.rs:4`（doc 提及
`crate::duplexagent::react`）。

**2026-10-08 新增在案的 doc-only 边**（`graph` 定层与 β 倒置的产物；均为散文
提及，门禁与 skill 均不看注释行，故不入违例、随手可清）：

| 位置 | doc 提及 |
|---|---|
| `session/stream_actor_lifecycle.rs:11`（模块头，解释为何端口落 session 而宽句柄在 graph）、`session/interrupt.rs:19,51` | `crate::graph`（β 倒置的设计说明；本端口是"会话 → graph 生产零"的机器保证所在） |
| `graph/hooks.rs:8`、`graph/hooks.rs:13` | `crate::runner` / `crate::global_resource_registry`（说明 hook 的安装方） |

另有 `session → workflow` doc-only 4 处（`stream_emitter.rs:616`、`session.rs:405,406` 等）
与 `graph → workflow` doc-only 5 处（`graph/mod.rs:36,41`、`graph/stream_topology.rs:6` 等）
——前者是 #4 修完后的散文残留，后者是"环被设计掉"的说明文字，两处都不再是代码依赖。

规则落地口径：**生产代码零违例**为过线标准；测试代码违例须在本文或收紧
文档中显式记录（如 #7；实施后新增 1 处——model_call_id_context 的
test-gated `rrc` 共入回归引用，见收紧文档 §5.1 实施备注）。

## §6 机器可验断言（评审 / CI 可复跑）

> **两种口径**（2026-10-08 明记）：本节 grep 是**粗口径**——不剥注释、不在
> `#[cfg(test)]` 处截断，故会命中散文（如 `store/index/simple.rs` 里解释"为何
> store 不命名 memory"的注释）；**权威口径是配套机器门禁**（`tests/arch_*.rs`：
> 剥注释 + 首个 `#[cfg(test)]` 截断 + 扫描面自检），两者结论不一致时以门禁为准。
> skill `openjiuwen-core-rule-check/check.sh` 取折中：剥掉行首 `//` 但不截断
> `#[cfg(test)]`（保留 TEST 计数）。

```bash
cd ~/code/jiuwen-core/crates/openjiuwen-core/src

# 断言一：第 1 层不依赖第 2 层及以上（生产口径）
# 违例即命中：session/context/controller/graph/operator/single_agent/duplexagent/
#            runner/a2a/remote_agent_access/global_(tool|resource)_registry/workflow/memory ...
# 2026-10-05（存储面归位 W 批 D7/R4）补入 memory 与 multi_agent_bridge——此前口径遗漏
#（memory 是第 2 层却未列入黑名单）；面归位后 store 命名 memory 的诱惑真实存在，须机器可验。
# 2026-10-08 补入 graph（定为第 3 层后，第 1 层不得上行；实测零命中）；第二轮再补
# operator（第 3 层），并把扫描面扩到 sys_operation / plugin（当日定为第 1 层）。
# 注：本断言不覆盖**同层互引**（`models → tools::tool_info` 收编边、`sys_operation` /
#    `plugin` 与三兄弟之间的互引），那由 §4 同层口径与 §3 注记判定。
grep -rnE "crate::(session|context|controller|graph|operator|workflow|single_agent|duplexagent|runner|a2a|remote_agent_access|global_(tool|resource)_registry|multi_agent_bridge|memory)" \
    models models.rs tools tools.rs store store.rs sys_operation plugin

# 断言二：第 2 层不依赖第 3 层及以上（controller / graph / operator 属第 3 层）
# 2026-10-08：graph 补齐——步 3 的 β 倒置后 session → graph 生产归零（余 3 处
# test-gated，§5 #13）；#4 session → workflow 已修（余 4 处 doc-only）；第二轮补
# operator（第 3 层）。第 2 层可用第 1 层全部，故 `context → sys_operation` 不入本断言。
grep -rnE "crate::(controller|graph|operator|workflow|single_agent|duplexagent|runner|a2a|remote_agent_access|global_(tool|resource)_registry)" \
    session context

# 断言三：agent 编排层不直连 a2a（经 remote_agent_access，规则二）
# 2026-10-08 第二轮：#10 收编为**文件级成文例外**——`duplexagent` 的三个 Java 镜像
# 文件（§3 注记）除名后，剩余命中即违例。
grep -rnE "crate::a2a" duplexagent single_agent | grep -v \
    -e 'duplexagent/remote_a2a_stream_bridge.rs' \
    -e 'duplexagent/delegation/remote_a2a_progress_event_parser.rs' \
    -e 'duplexagent/delegation/remote_agent_delegation_rail.rs'

# 断言三·边界：例外文件只许 client 面（`a2a::client::*` / `a2a::common::*` /
# `a2a/mod.rs` 里 client 型的顶层别名，如 `crate::a2a::{A2aClient, A2aClientConfig}`）
# ——命中服务端面即违例（期望零命中；`a2a::http` 是 `pub use client::http`，属 client 面）。
grep -rnE "crate::a2a::(server|server_message_convert_util)" \
    duplexagent/remote_a2a_stream_bridge.rs \
    duplexagent/delegation/remote_a2a_progress_event_parser.rs \
    duplexagent/delegation/remote_agent_delegation_rail.rs

# 断言四：session/基建层不得读进程级端口（规则三/四；runner 与 agent 编排层为合法消费方）
grep -rnE "crate::global_(tool|resource)_registry|crate::multi_agent_bridge" \
    session context models models.rs tools tools.rs store store.rs

# 断言五：a2a/client 不得反向引用 a2a/server 或上层
grep -rnE "crate::a2a::server|crate::(runner|duplexagent|single_agent|session)" a2a/client

# 断言八：workflow 的 components 之外不得引用 agent 编排层
# （§3 的组件级豁免仅限 workflow/components/；本断言即其边界）
grep -rnE "crate::(single_agent|agents)" workflow | grep -v "^workflow/components/"

# 断言九：第 4 层带内边不得反向外溢
# （§3 注记第 1 行：multi_agent 可 → single_agent，但 single_agent/duplexagent
#   不得 → multi_agent；multi_agent 也不得横向 → duplexagent。
#   注：multi_agent 落地前二者零命中，本断言即其落地后的边界。）
grep -rnE "crate::multi_agent" single_agent duplexagent
grep -rnE "crate::duplexagent" multi_agent

# 断言十：第 2 层 memory 不得依赖第 3 层及以上（黑名单口径，2026-10-04）
# 2026-10-08 补入 graph（第 3 层）与 agents（single_agent 门面），并补齐同层 context
# （memory 与 session/context 互不引用）——与机器门禁 arch_memory_layers.rs 的黑名单逐项一致。
grep -rnE "crate::(session|context|controller|graph|workflow|single_agent|agents|duplexagent|multi_agent|runner|a2a|remote_agent_access|global_(tool|resource)_registry|multi_agent_bridge)" \
    memory memory.rs

# 断言十一：memory 不得依赖 harness crate（core → harness 成环，禁止）
grep -rnE "openjiuwen[_-]harness" memory memory.rs
grep -nE "openjiuwen-harness" ../Cargo.toml    # 期望：零命中

# 断言十四：graph 不得依赖第 3 层及以上（2026-10-08 定层；生产口径）
# 配套机器门禁 tests/arch_graph_independence.rs（同口径 + 扫描面自检）。
# 2026-10-08 第二轮：operator 定为第 3 层 → 补入黑名单；sys_operation / plugin 定为
# 第 1 层（下行合法），**有意不列**。
grep -rnE "crate::(controller|operator|workflow|duplexagent|single_agent|agents|multi_agent|a2a|runner|remote_agent_access|global_(tool|resource|model)_registry|multi_agent_bridge|jiuwen_)" \
    graph graph.rs

# 断言十五：controller 不得依赖第 3 层同层与第 4 层及以上（2026-10-08 第二轮；
# 生产口径）。**唯一例外**是 §3 注记的成对边四型。配套机器门禁
# tests/arch_controller_layers.rs（同口径 + 白名单逐行判定 + 扫描面自检）。
grep -rnE "crate::(graph|operator|duplexagent|multi_agent|workflow|agents|a2a|runner|remote_agent_access|global_(tool|resource|model)_registry|multi_agent_bridge|jiuwen_)" \
    controller
grep -rnE "crate::single_agent" controller \
    | grep -vE "BaseAbilityManager|AgentCard|ReActAgent|ReActAgentConfig"

# 断言十六：single_agent 不得命名 duplexagent（2026-10-10 E 批后；生产口径）
# 第 4 层带内**反向**边（§3 注记第 1 行的沿革）此前**无任何门禁**——它靠 §1
# 「带内互引合法」笼统覆盖，故断言九（只守 `crate::multi_agent`）与断言三
# （只守 duplexagent → a2a）都不拦它。本断言补上：E 批后 `single_agent` 对
# `crate::duplexagent` 的生产命中应只剩下面这一处例外文件。
# **例外为文件级**（形状同断言三的三个 Java 镜像文件）：`single_agent/rail/mod.rs`
# 整文件除名——其中的 `AgentRef::as_duplex_host_agent` 及其 override 随
# `duplex` feature 门控（`#[cfg(feature = "duplex")]`），本层的粗口径 grep 不剥 cfg。
# 已知粗糙面：该文件内其余位置若出现 `crate::duplexagent` 亦不会被拦（留白——
# cfg 感知门禁待 P4 关 `duplexagent` 模块时一并做）。
grep -rn 'crate::duplexagent' single_agent | grep -v -e 'single_agent/rail/mod.rs'

# 断言十七：single_agent 不得命名 remote_agent_access（2026-10-11；生产口径）
# §2 规则二（第二轮修订）把该栈的消费方收窄为**两个**——`duplexagent` 与
# `runner/server_adapter`（后者只取 `dmq` 半边）。`single_agent` 实测**零命名**
# （`src/single_agent` + `src/agents.rs`）；本轮把它从规则二的关系图中移出，
# 本断言即那道边界的机器保证。形状同断言十六：文件级除名（当前为空集）。
# 注意与断言三一起读：`single_agent` 对 a2a 面**零接触**——断言三禁其直连
# `crate::a2a`，本断言又断掉经旁路；日后要接入须先补 §2 规则二（§7.3 规则先行）。
grep -rn 'crate::remote_agent_access' single_agent agents.rs
```

（2026-10-08 现状：断言一/二/三（除名后）/四/十/十一/**十四**/**十五**生产零命中
——断言二随 graph 定第 3 层补入 `crate::graph` 后仍为零（β 倒置把 `session → graph`
的生产命中清空，余 3 处 test-gated 见 §5 #13）；断言十四/十五为同日新增的两条层界
（graph / controller）。第二轮把 `operator` 补进断言一/二/十四，把扫描面扩到
`sys_operation` / `plugin`，并给断言三加了例外文件除名与边界判据。断言一余 test-gated
1 处 + #7 的 store 测试 12 处；#4/#8/#9/#10 已全部处置（见 §5）。
配套机器门禁**五件**：`tests/arch_store_layers.rs` / `arch_memory_layers.rs` /
`arch_multi_agent_layers.rs` / `arch_graph_independence.rs` / `arch_controller_layers.rs`
——后两件均为 2026-10-08 新增/扩面，controller 一件把 §3 注记的成对例外写成**逐行
白名单判定**（黑名单 + 白名单双判，含扫描面自检）。）

（**2026-10-10 现状（E 批 `54a5746`）**：新增**断言十六**（`single_agent` 不得命名
`duplexagent`，文件级除名 `single_agent/rail/mod.rs`）——E 批消除了第 4 层带内
**反向**边 `single_agent → duplexagent` 的 4 处生产命中（3 处彻底消除、1 处随
`duplex` feature 门控），而**这条反向边此前无任何断言把守**（靠 §1「带内互引合法」
笼统覆盖，断言九只守 `crate::multi_agent`、断言三只守 duplexagent → a2a）。
断言十六现为生产零命中（除名后）。门禁仍为**五件**——断言十六落在
`arch_multi_agent_layers.rs` 内（该件本就是第 4 层带的门禁），未新增文件。
`Cargo.toml` 同时新增 `duplex` 刀（并入 `default`；仅门控声明点，`lib.rs:35` 的
`pub mod duplexagent` 与 9 个调用点待 P4 随刀门控，故 `--no-default-features`
暂不能整体通过编译）。）

（**2026-10-11 现状（规则二第二轮修订）**：新增**断言十七**（`single_agent` 不得命名
`remote_agent_access`，文件级除名、当前为空集，落在 `arch_multi_agent_layers.rs` 内
——门禁仍为**五件**）。同批把 `remote_agent_access` 的消费方口径收窄为**两个**
（`duplexagent` 两半都取 / `runner/server_adapter` 只取 `dmq` 半边）：原规则二关系图与
§4 速查表写的"`{duplexagent, single_agent}`"里，**`single_agent` 实测零命名**（把允许
方向写成了现存边）、**`runner` 被漏记**，两处一并更正——见 §2 规则二注与 §4 两行。
本次是**口径更正**，不是新造约束：两侧代码在更正前后**都是零改动**（`single_agent`
早已零命中、`runner` 早已在 §4 的 `a2a/server / runner` 行按"经规则二旁路访问
a2a/client"放行）。）

（2026-09-30 §5.1–§5.3/§5.6 实施后：断言一生产零命中——余 test-gated
共入回归引用 1 处 + #7 store 测试 12 处；断言二命中 #4（session→workflow，
§5.5 延后）。同日规则一修订：controller 归入第 3 层，断言一/二口径相应
纳入 `controller`/`workflow`（复核：基建层对两者零命中）。同日规则检查
（skill `openjiuwen-core-rule-check`，文件在
`hupii_docs/skills/openjiuwen-core-rule-check/`（2026-10-08 起**正本在仓内**
`.claude/skills/openjiuwen-core-rule-check/`，hupii_docs 侧转为归档副本），含断言六 controller 上行、
断言七端口自身上行）新命中：断言三 → #10、断言六 → #9、断言七-端口 →
#11。断言范围仅限非 `jiuwen-` 前缀模块。2026-10-03 随 C34.5 拍板新增断言八（`workflow/components → single_agent` 豁免的边界：豁免不外溢到 engine/门面）。**同日五次拍板新增断言九**（§3 注记第 1 行的第 4 层带内边之边界：`multi_agent → single_agent` 合法，反向与横向均不合法；`multi_agent` 未落地，当前应零命中）。**2026-10-03 M02 后**：断言一/二/四的端口口径由 `global_tool_registry` 扩为 `global_(tool|resource)_registry`（旧路径经 `lib.rs` re-export 仍在，两名字都要盯），断言七-端口随 #11 处置转环闭；port 文件本身新增机器门禁 `tests/arch_multi_agent_layers.rs::port_must_not_depend_on_upper_layers`（含 `single_agent` 三型白名单，D9）。**2026-10-04**：随 `memory` 层位生效（D4）新增**断言十/十一**（`crate::memory` 的上行依赖黑名单 + harness 成环黑名单），配套机器门禁 `tests/arch_memory_layers.rs`（复刻 `arch_multi_agent_layers` 的源码扫描形状，另含白名单断言十二/十三）；`memory` 内部三块（`long_term` / `graph` / `lite`）互为**模块内子模块依赖**，不受本组断言约束。）**2026-10-05**：随存储面归位（《jiuwen-core-存储血统与命名对照》W 批 D1/D7）**扩充断言一黑名单**，补入 `memory` 与 `multi_agent_bridge`（此前口径遗漏——`memory` 是第 2 层却未列入，归位后 `store` 命名 `memory` 的诱惑真实存在）。同时 `tests/arch_memory_layers.rs` 的白名单断言十二**口径不变**（`crate::store` 早已在白名单内，归位后 memory 对它的引用只是变多）。**2026-10-10（E 批 `54a5746`）**：新增**断言十六**（`single_agent` 不得命名 `duplexagent`，文件级除名 `single_agent/rail/mod.rs`，落在 `arch_multi_agent_layers.rs` 内——门禁仍为五件）。该断言补的是一个**此前的门禁空白**：第 4 层带内**反向**边 `single_agent → duplexagent` 一直只靠 §1「带内互引合法」笼统覆盖，断言九（只守 `crate::multi_agent`）与断言三（只守 duplexagent → a2a）都不拦它。同批消除该边 4 处生产命中——见 §3 注记第 1 行的沿革（判据收窄）与 §4 的 `duplexagent / single_agent` 行。

## §7 修改流程约束

1. **任何代码修改**在 review 时对照 §4 速查表：新增的 `use` 路径若从下层
   指向上层，一律拒绝。
2. **新的跨层依赖诉求**（含把类型/trait 搬家）：先判断归属——"主题跟接口
   表达，归属跟机制走"；类型被谁消费、机制在谁那里，决定它落在哪层。
3. **规则未覆盖的模块**（§8 待归类清单）之间新增依赖时，先在本文件补规则
   条目，再动代码——规则先行，代码随后。
4. 修复 §5 违例时同步更新《…依赖收紧-方案与计划》的结论与本表状态。

## §8 模块归类现状（已归类行的沿革 + 待归类清单）

以下**范围内**模块暂未出现在各条规则中，相互间的新增依赖需先补规则。已归类的
模块其行予以保留并标注沿革（便于追溯定层依据），**不再适用本节的"先补规则再动
代码"约束**。

| 模块 | 现状备注 |
|---|---|
| ~~`graph`~~ **已归类 2026-10-08：第 3 层**（§1 ◇ / §4 有行 / 门禁 `tests/arch_graph_independence.rs`） | 原备注"零依赖接口面下沉（Java 图引擎契约），被 store/session 消费（§3 已拍板合法），但自身层级未定"**已过时**：两条上行边（`store → graph`/`session → graph`）于 2026-10-08 生产归零（graph-store 面下沉 + β 倒置），graph 实测出边仅 `common`/`session`/`store`（皆下行），故定为第 3 层、与 `controller` 同层互不引用；消费方只有第 4 层 `workflow`（生产 55 处） |
| ~~`workflow`~~ **已归类 2026-10-08：第 4 层**（§1 ◆ / §4 有行 / 断言八为 `components/` 豁免边界） | 原备注"编排类；session→workflow 现存违例（§5 #4）待反转后重新归类"**已办**：`session → workflow` 生产归零（步 1 `050c9ea`，`WorkflowChunk` 归 `session/stream`，§5 #4 关）；`workflow` 与 agent 编排带平行、不属带内（跨模块同层边不豁免）。**2026-10-03 起 `components/` 子面已归类**（§4 已补行，含 `→ single_agent` 的组件级豁免，见 §3）；`components/resource/` 对 `retrieval`/`memory` 外部子系统**不经依赖**，以注入 trait 访问（§3 注记，2026-10-03 C35 拍板）。**已落地**（C35.1 `f804a51` + C35.2+C35.3 `f70749b`）：`resource/retrieval_backend.rs` （`KnowledgeRetrievalBackend`）与 `resource/long_term_memory.rs`（`LongTermMemory`）为 Rust 独有文件，两条子系统在 `resource/` 下**零 `use`**。**C36.1 `b25d756`**：`components/tool/` 的 `ToolComponent` 持 `Arc<dyn Tool>`（`crate::tools::tool_card::Tool`，第 1 层基建，属合法下行边）——工具**显式注入**（`bind_tool`）取代 `Runner.resource_mgr.get_tool`；同批给 `Tool` 加 `is_restful_api() -> bool` 探针（默认 `false`、`RestfulApi` 覆写 `true`）替代 `isinstance(tool, RestfulApi)`，因 `tools::service_api` 在 crate 私有子树、公开 trait 不能出借 downcast（`RestfulApi` 对外面零改动）。**C36.2 `b9eb4d2`**：`components/tool/http/` 持**外部 crate `reqwest`**（`aiohttp` ⇒ `reqwest`，**不新增依赖**）——属外部 crate，非 crate 内模块边，不触及分层判据；本移植第一处真网络 IO，测试替身按 `testing.rs` 惯例自建（`tokio::net::TcpListener` 回环假服务，不引入 `wiremock`/`httpmock`）。**C37.1 `d3ebfb8`**：`workflow/visualization/` 是 `workflow` 的**子模块**，**不新增跨层边**——它在 Python 侧位于 `graph/visualization/`，Rust 侧**改挂 `workflow/` 之下**：`drawable.py:21-22,53-57` import 了 `openjiuwen.core.workflow`，照原路径放 `graph/` 会踩 `arch_graph_independence`。包内只依赖 `workflow` 自身（`engine`/`base`/`components`）与 `graph::pregel::router`；唯一跨面往来是 `Selector::drawable_branch_targets()` 探针（默认 `None`）与它返回的 `DrawableBranchRouter { targets, datas }` 落在 `graph/pregel/router.rs`——**因 `Selector` 命名了它**，方向仍是 `workflow → graph`，`graph` 侧不出现任何 `workflow` 类型（门禁原样通过） |
| ~~`plugin`~~ **已归类 2026-10-08：第 1 层**（§1 ‡ 脚注 / §4 有行） | 原备注"未核查、未归类（仍待拍板）"**已办**（第二轮第 6 项）。实测：**零 crate 内出边、全 crate 零消费方**（9 文件 / 1,393 行，`lib.rs:47` 已 `pub mod plugin;`）；扩展点自持 ABI 类型（`ContextEngineVTable` / `ToolSearchVTable` / `ModelPolicySnapshot`），不命名 `context` / `tools` / `models`。处置口径"**保留并定层**"（2026-10-08 拍板）——**不删** |
| ~~`operator`~~ **已归类 2026-10-08：第 3 层**（§1 ◇◇ 脚注 / §4 有行） | 原备注"未核查、未归类"**已办**（第二轮第 6 项）。实测出边 common 11 / models 8 / session 7 / tools 4（最高到第 2 层），消费方只有第 4 层 `single_agent`（生产 1）；与 `controller` / `graph` 平行互不引用（零命中）。**门禁**：断言一/二/十四的黑名单已含 `operator`（`arch_graph_independence.rs` 的黑名单同步） |
| ~~`sys_operation`~~ **已归类 2026-10-08：第 1 层**（§1 † 脚注 / §4 有行） | 原备注"未核查、未归类"**已办**（第二轮第 6 项）。实测出边只有 `common`（生产 2，干净基座），被 `context`（第 2 层，生产 2）与 `runner`（第 5 层，生产 2）消费——定第 1 层后两条边自动合法；`SysOperationCard` 承 `common::schema::BaseCard` |
| `agents`（门面文件） | single_agent 的公开门面（`pub mod agents;`，`agents → single_agent` 生产 16），视同 single_agent 的对外别名——**层位随 single_agent 定第 4 层**，故已进入 store/memory/graph 三件门禁的黑名单（`crate::agents`）与断言八/十的口径 |
| `models.rs` / `tools.rs` / `store.rs` | 与同名目录共同构成模块根（2018 布局），按所属模块归类，非独立模块 |

**范围外**（`jiuwen-` 前缀，暂不约束、暂不归类）：`jiuwen-a2x`、
`jiuwen-adf`、`jiuwen-awareness`、`jiuwen-context`、`jiuwen-memory`、
`jiuwen-model-router`。（`jiuwen-model-router` 为 2026-10-03 补录：该目录确实
存在于 `src/` 下，此前头部与本节均未列。）**2026-10-04 更正**：规则一第 2 层的
`memory` 层位**已由 `src/memory` 正式承接**（D4），故 `jiuwen-memory` 目录**不再**
代表该层位、不再"纳入范围时自动受第 2 层约束"——它是**彻底的范围外外部代码仓**
（不读不写）；`crate::memory` 与 `src/jiuwen-memory` 分属两个模块，无任何关系。
