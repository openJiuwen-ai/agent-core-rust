//! openjiuwen-core — Rust rewrite of the openjiuwen Python agent framework.
//!
//! # 模块分层（依赖单向，自底向上）
//!
//! 1. 基建：`common`（异常/配置/tag/result）、`skills`（`SKILL.md` 注册表 +
//!    GitHub 拉取 + 提示词文本；知识资产面，非执行面；一级刀 `skills`，无二级刀，
//!    仅 L2/`full`）、`store`（kv + checkpoint
//!    持久化基建）、`tools`（门面）、`global_resource_registry`（进程级
//!    `ResourceMgr` 视图族：工具/模型/agent 三端口，安装自
//!    `Runner::global()`；旧路径 `global_tool_registry` /
//!    `global_model_registry` 为 re-export 别名）、`multi_agent_bridge`
//!    （进程级团队端口：跑 agent + 触发 team 事件，同样安装自
//!    `Runner::global()`）
//! 2. 领域私有层：`context`（`context.rs` 门面文件 + `context/` 内部树，
//!    子模块 `pub(crate)`，见该文件的模块注释）/ `agent_base`（所有 agent
//!    共用的契约与底座：`BaseAgent`、`AgentCard`、能力/回调管理、提示词、
//!    中断、`ReActConfig`、通用 rail 契约与写回通道；经 `agents` 门面）/
//!    `react_agent`（ReAct 实现 + 运行时，由原 agent 实现模块改名而来）/ `session`（原
//!    `foundation` 已物理并入顶层
//!    `models` / `tools` 门面，见《jiuwen-core-foundation拆解-方案与计划》；
//!    原 `session/checkpointer` 已物理并入 `store/checkpoint`）/
//!    `memory`（长期 / 图谱 / 文件型三块平行记忆引擎，互不依赖；
//!    外部存储与事件钩子走注入面，见 `memory.rs`）/
//!    `awareness`（感知触发引擎——结构化条件 ECA，迁移自 Jiuwen-BBP
//!    openjiuwen_extension 的 information + trigger 包；crate 内仅依赖
//!    `common`，存储自含，见 `awareness.rs`）
//! 3. 协议与编排：`a2a`、`remote_agent_access`（远程
//!    agent 访问栈）、`duplexagent`、`multi_agent`（agent 团队；与
//!    `duplexagent` / `react_agent` 同属第 4 层一个带，带内只留
//!    `multi_agent → react_agent` 一条边，另两向由
//!    `tests/arch_multi_agent_layers.rs` 把守）、`controller`、`workflow`、
//!    `graph`、`operator`、`plugin`
//! 4. 执行入口：`runner` —— **仅 FFI（jni/napi/py/capi）、示例与集成
//!    测试消费**；crate 内生产代码不回指（读工具/模型/agent 走
//!    `global_resource_registry`，读会话走 `session`；cfg(test) 除外）。

pub mod a2a;
// —— 感知触发引擎（结构化条件 ECA）：information 中心端口 + trigger 运行时，
//    迁移自 Jiuwen-BBP openjiuwen_extension（expression 包不在迁移范围）。
//    第 2 层，crate 内仅依赖 common（存储自含，rusqlite 随 awareness-sqlite
//    feature 刀）；门禁 tests/arch_awareness_layers.rs。OpenSpec change：
//    openspec/changes/2026-10-29-awareness-eca-migration/。
//    整门面随 `awareness-core` 基刀出图（l0 不带任何 awareness 刀；
//    `awareness` 组 = core + sqlite，l1/full 恒带）。 ——
#[cfg(feature = "awareness-core")]
pub mod awareness;
// —— 2026-11-01（C04）：所有 agent 共用的契约与底座（原 agent 实现模块的 base
//    子模块一族）独立成 `agent_base`；与 `react_agent` / `controller_agent` /
//    `duplexagent` 并列、无反向依赖。对外仍只经 `agents::*`。 ——
mod agent_base;
pub mod common;
/// Public context facade — the only external access to the context engine
/// tree (`context/`, `pub(crate)` submodules).
pub mod context;
pub mod controller;
// —— 2026-11-01（C03）：`controller` 的 `BaseAgent` 适配器独立成模块，与
//    `react_agent` 的 ReAct 实现无共享；对外仍只经 `agents::ControllerAgent`。
//    C06：整块随 `controller_agent` 刀出图（含其注册表；`a2a_server` 闭包已补）。 ——
#[cfg(feature = "controller_agent")]
mod controller_agent;
// —— 分层 feature 刀（§3.1）：`duplexagent` 整模块随 `duplex_core` 刀出图
//    （`duplex_local` / `duplex_agent` 均蕴含本刀）。provider 侧
//    `agent_base::rail::AgentRef::as_duplex_host_agent` 的定义/override
//    同行门控（E 批 2026-10-10 落，见 `agent_base/rail/agent_ref.rs`）；`duplexagent/`
//    内 9 个调用点随本行消失，无需各自 cfg。关刀后 a2a/server 的宿主执行器一族
//    也随之出图（`a2a_server` 声明式闭包带本刀）。 ——
#[cfg(feature = "duplex_core")]
pub mod duplexagent;
// —— 分层 feature 刀（§3.1）：`graph` **折进 `workflow` 的闭包**（表中唯一
//    「消费方只 1 刀」的折叠案例——实测 `crate::graph` 生产只被 `workflow` 命名），
//    故与 `workflow` 同行门控、不单列 feature 名。crate 内其余对 `graph` 的命名
//    全在注释或 `#[cfg(test)]` 内（规则 §5 在案 #2/#5），随本行一并出图。 ——
#[cfg(feature = "workflow")]
pub mod graph;
// —— 2026-10-11（C06 门面收窄）：两个**进程级端口**不对外（清单文档 Q10）。
//    安装点在 `Runner::global()`，消费方全在 crate 内（agent 编排层 / runner /
//    workflow components 的模型视图）⇒ 转 `pub(crate)`，对外零项。
//    两个旧路径别名同降 `pub(crate) use`——crate 内旧路径不变，crate 外一并消失。 ——
pub(crate) mod global_resource_registry;
/// 旧路径别名（零调用点 churn）：`crate::global_tool_registry::global()`。
pub(crate) use global_resource_registry::tools as global_tool_registry;
/// 旧路径别名（零调用点 churn）：`crate::global_model_registry::global()`。
pub(crate) use global_resource_registry::models as global_model_registry;
pub mod memory;
pub mod models;
// —— 分层 feature 刀（§3.1）：`multi_agent` 整模块随 `multi_agent` 刀出图。
//    `runner` 的团队面（`ResourceMgr` 的 agent-group 注册表、`Runner::run_agent_group*`）
//    同行门控（§4.1），关刀后 L0/L1 不再带团队编排。 ——
#[cfg(feature = "multi_agent")]
pub mod multi_agent;
// —— 2026-10-11（C06 门面收窄）：B 类端口同 `global_resource_registry` 不对外
//    ——安装自 `Runner::global()`，消费方只有 multi_agent 与 runner（皆 crate 内）。 ——
pub(crate) mod multi_agent_bridge;
// —— 2026-10-11（C05 门面收窄）：`operator` 整模块转 `pub(crate)`，对外零项
//    （实测零 in-scope 外部消费方；crate 内唯一消费者是 `agent_base/ability.rs`）。
//    子模块的 `pub mod` 与 crate 内深路径全部不变。 ——
pub(crate) mod operator;
// —— 分层 feature 刀（§3.1）：`plugin` 是宿主侧动态库插件管理器，唯一 crate 内消费方
//    是 `memory/external/plugin_provider.rs`（同刀门控）。无 plugin 的档位（L0/L1）
//    不加载动态库插件，该 memory provider 也就不存在。 ——
#[cfg(feature = "plugin")]
pub mod plugin;
pub mod remote_agent_access;
pub mod runner;
pub mod session;
// —— `skills` 是**第 1 层**知识/资产面（`SKILL.md` 注册表 + GitHub 拉取 +
//    提示词文本），crate 内依赖只有 `common`；不是执行面（无 `Tool::invoke`），
//    故不并入 `tools`。一级刀 `skills`，无二级刀，只进 `full`（L2 = `full`）。
//    对外只经 `agents::skills::*` 转发，暂无 `openjiuwen_core::skills` 根门面。 ——
#[cfg(feature = "skills")]
mod skills;
pub mod store;
pub mod sys_operation;
pub mod tools;
// —— 分层 feature 刀（§3.1）：`workflow` 整模块随本刀出图，`graph`（折进本刀，
//    见上）随之。闭包里的 `react_agent` 一项按 §3 的**组件级豁免**只对
//    `workflow/components/` 成立（L4 带内边，规则 §3 注记）；`memory`（薄壳）
//    与 `store::checkpoint` 是下行边、由底座与本刀闭包分别保证。 ——
#[cfg(feature = "workflow")]
pub mod workflow;

/// Public agent facade — the only external access to the agent modules
/// (`agent_base` / `react_agent` / `controller_agent` / `duplexagent`).
pub mod agents;
// —— 2026-11-01（C05）：原 agent 实现模块整体改名 `react_agent`（ReAct 实现 +
//    运行时）；模块门面短路径 `crate::react_agent::ReActAgent` 见其 `mod.rs`。
//    C06：整块随 `react_agent` 刀出图（含其注册表半边）。 ——
#[cfg(feature = "react_agent")]
mod react_agent;
