//! B07 — `multi_agent` 面（openjiuwen-napi 接口规范 §3 / §4 / §6 / §7）。
//!
//! 团队（agent team）面：句柄生命周期 + 成员登记 + 执行（同步/流式）+ 队内通信
//! + 订阅自省，共 **20** 个接口，前缀 `multiAgent`（§3 域前缀白名单）。
//!
//! # 可达面（本模块只认 `multi_agent` 根门面 + 两个 pub 子分组）
//!
//! C13 门面收窄后 `config` / `schema` / `team` 三个子模块是 `pub(crate)`，
//! `team_runtime` / `teams` 保留分组（组内平铺）。故本模块只用：
//! `multi_agent::{AgentRef, BaseTeam, TeamCard, TeamConfig}`、
//! `multi_agent::teams::{HandoffTeam, HandoffTeamConfig, HierarchicalMsgbusTeam,
//! HierarchicalTeamConfig, SupervisorAgent, HierarchicalToolsTeam}`、
//! `multi_agent::teams::hierarchical_tools::HierarchicalTeamConfig`（tools 那份**未**在
//! `teams` 层转出，只能走深路径）、
//! `multi_agent::teams::hierarchical_msgbus::{p2p_ability_manager, supervisor_agent}`
//! 的两个缺省常量、`multi_agent::team_runtime::TeamRuntime`、
//! `agents::{AgentCard, BaseAgent, ReActAgent, ReActAgentConfig}`、
//! `models::{ModelClientConfig, ModelRequestConfig}`。
//!
//! # 句柄模型：一份「团队说明书」+ 一个活实例 + 一个运行时
//!
//! [`TeamEntry`] 三件套：
//!
//! * `spec` —— **说明书**（`TeamSpec`）：种类 + 队卡 + 该种类的完整配置 + 成员
//!   （卡 + provider）+ 订阅对。它同时是 `multiAgentGetCard` 的取数处、`multiAgentConfigure`
//!   的落点，以及**流式执行重建实例的唯一输入**。
//! * `live` —— **活实例**（`LiveTeam`，三种具体团队类型的枚举）：`multiAgentAddAgent`
//!   / `RemoveAgent` / `Configure` / `InvokeAsync` 都落在它身上。
//! * `runtime` —— 活实例的 `Arc<TeamRuntime>`（`live.runtime()` 的克隆）：`Start` / `Stop`
//!   / `IsRunning` / `SendAsync` / `Publish` / 订阅面 / 成员与订阅自省都直接走它，
//!   **不需要 `live` 锁**。
//!
//! ## 为什么是枚举而不是 `Box<dyn BaseTeam>`
//!
//! core 的三个具体团队对 `add_agent` 的**覆写位置不一致**，这正是本层必须知道具体类型的
//! 原因（不是风格选择）：
//!
//! * `HandoffTeam::add_agent` 是**固有**方法（trait 未覆写）——它除了登记运行时，还把
//!   provider 存进 `self.agent_providers`（`run_chain` / `_ensure_internal_agents` 靠它）；
//!   若经 `Box<dyn BaseTeam>` 调到 trait 默认实现，provider 表就是空的，`invoke` 会跑不起来。
//! * `HierarchicalToolsTeam::add_agent` 是**三参固有**方法（带 `parent_agent_id`），
//!   trait 未覆写——经 trait 调用会丢掉 `pending_children` 记账，`setup_hierarchy` 就接不上线。
//! * `HierarchicalMsgbusTeam` 反而**覆写**了 trait 的 `add_agent`（监督者超时那一支）。
//!
//! 故本层持三种具体类型，按种类分派（见 [`add_member`] / [`LiveTeam`]）。顺带：trait 的两参
//! `add_agent` 与 tools 的三参固有方法同名不同参，直接调用无歧义。
//!
//! ## 成员的构造（provider）
//!
//! `AgentFactory = Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync>` 在 napi 侧**可写**
//! （`agents::BaseAgent` 可命名），故宿主给一份 JSON 就能造出 provider：
//!
//! * `{"kind":"react"}` —— `ReActAgent::new(card)`（+ 可选 `ReActAgentConfig`）；
//! * `{"kind":"supervisor"}` —— `SupervisorAgent::create(agents, modelClient, modelRequest,
//!   card, systemPrompt, maxIterations?, maxParallelSubAgents?)`，拿回 `(AgentCard, AgentFactory)`。
//!
//! # ⚠ 执行形态与 `block_on` 安全性（本批的判据，沿用 B06）
//!
//! 判据是**「这个面会不会 await 宿主回调」**：
//!
//! * **会** ⇒ 只能 form A（spawn-后-立即返回，规范 §6.2）：`multiAgentInvokeAsync`
//!   / `multiAgentStream` / `multiAgentSendAsync`。napi 没有 `AttachCurrentThread`
//!   （见 `napi_controller_agent.rs:39-49` 的死锁注记），主线程 `block_on` 时 tsfn 的
//!   `call_js_cb` 永不触发——团队里每个 agent 的模型调用都可能是宿主注册的自定义模型。
//! * **不会** ⇒ 同步面可安全 `block_on`：`Create`（建实例 + 登记成员）、`Start`/`Stop`
//!   （总线起停）、`Subscribe`/`Unsubscribe`（订阅表插入/删除）、`Publish`（入队即返回，
//!   消费在总线自己的任务里）、`AddAgent`（登记走全局 agent 注册表的短临界区，core 从不在
//!   持写锁时等宿主回调）。
//!
//! **`multiAgentPublish` 是同步面**（对应 `workflowStream` 的 form A）而
//! `multiAgentSendAsync` 是异步面——差别在语义：`send` 要等**收件人跑完**（会回调宿主），
//! `publish` 只把消息投进队列就返回（订阅方的执行在总线消费者任务里继续）。两者都照 core
//! 的形状，不做对称化。
//!
//! # 锁序（两条锁，各自纪律）
//!
//! * `entry.spec`：`std::sync::Mutex`——**只在栈帧内持锁**（读快照 / 写镜像），**绝不跨 `await`**。
//! * `entry.live`：`tokio::sync::Mutex`——执行面 `lock().await`（跨 `await` 持锁，守卫要 `Send`）；
//!   **同步**的成员/配置变更面一律 `try_lock`，拿不到就报 `ERR_MULTI_AGENT_BUSY`（120602）
//!   而**不排队**（B05 的锁纪律：绝不制造「主线程等锁、锁在等主线程回调」的自锁）。
//!   `IsRunning` 是 M2 布尔面，忙时落 0。
//!
//! # ⚠ 流式执行：core 的 `stream` 吃掉实例 ⇒ 本层**按调用重建**
//!
//! `BaseTeam::stream(self: Box<Self>, …)` 收的是所有权（Rust 没有 `async with` 的等价物），
//! 且 `HandoffTeam` **没有**运行时注入口（`new(card, Option<Config>)` 而已）。若把活实例交出去
//! 流一次就废了。故 `multiAgentStream` 的做法是：**照说明书重建一个临时实例**（新运行时 +
//! 逐个重新登记成员 + 逐条重新应用订阅）来跑这一条流，活实例原样不动。
//!
//! 语义代价（**已知并接受**）：流跑在**独立运行时**里，与活实例不共享总线状态；由于成员/订阅
//! 都是从说明书重建的，可观测行为一致（每轮消息本来就由 provider 现造 agent 实例）。**反过来**
//! 也带来一个好处：流与 `InvokeAsync`/`SendAsync` 不抢 `live` 锁，同一句柄可并发跑多条流。
//!
//! # 运行时起停（`Start` / `Stop` / `IsRunning`）
//!
//! core 的 `Runtime::send`/`publish` 内部有 `ensure_started()`——**执行面会自动起总线**。
//! 故 `multiAgentStart` 不是执行的前置条件（Python 侧也不是）；它是显式的运行时控制面，
//! 用于「提前起、观察 `IsRunning`、跑完停」。注意**不看 `is_running` 直接发消息不会静默丢失**
//! （这正是 core 的 `ensure_started` 兜住的坑）。
//!
//! # 宿主调用次序（写进文档的推荐流程）
//!
//! ```text
//! runnerStart()                      // 成员登记要全局 agent 注册表（ResourceMgr）
//!   → multiAgentCreate(configJson)   // 建团队句柄（kind/card/config）
//!   → multiAgentAddAgent(handle, providerJson) ×n
//!   → multiAgentSubscribe(handle, agentId, topic) ×n   // 可选
//!   → multiAgentStart(handle)        // 可选（执行面会自动起）
//!   → multiAgentInvokeAsync(handle, messageJson, onDone)
//!       或 multiAgentStream(handle, messageJson, onChunk)
//! ```
//!
//! `multiAgentAddAgent` 的失败会**原样透传 core 的 A 类错误**（例如没起 runner 时的
//! `Runner.resource_mgr not available`），不做重编号（规范 §7.1）。
//!
//! # 帧协议（规范 §6.3）
//!
//! * `multiAgentStream(…, onChunk)`：每个 chunk 一帧 `onChunk(type, payloadJson)`
//!   （`type` = `OutputSchema.type_`，`payload` 是其 `payload` 的 JSON），收尾帧
//!   `onChunk("stream_end", "{}")`；重建实例失败时先补一帧
//!   `onChunk("stream_error", <错误字典>)`。**团队流的预检错误本来就是普通帧**
//!   （`OutputSchema::error` ⇒ `type="error"`，core 的既有口径）。
//! * `multiAgentInvokeAsync` / `multiAgentSendAsync(…, onDone)`：跑完一帧
//!   `onDone(resultJson)`——成功是结果 JSON，失败是 A 类错误字典。
//! * 三个执行面都**立即返回** `{"result_type":"started"}`（与 B03/B05 同形）。
//! * **无 poll**（规范 §6.2：poll 语义只留给 `a2aSendStreaming*`）。
//!
//! # 有意**不**暴露的面（对计划 §3.4 ③ 的复核结论）
//!
//! 计划里列过团队的**会话**面（`SessionCreate` / `SessionWriteback`）。本批**不做**，理由是
//! core 的团队会话是**调用方持有**的（`invoke(message, Some(session))` 时
//! `with_standalone_*_context` 只把会话原样转交，**不**做 `pre_run` / `bind` / `cleanup_session`
//! / `commit` / `flush_checkpoint` 那一整套收尾），把这半条生命周期交给宿主等于让宿主裸用
//! core 内部协议；而多轮接续本来就走 `messageJson.conversation_id`
//! （`make_team_session` 认它，Python 宿主也是这么用的）。故会话面**不设**，
//! 该复核结论记在方案 §3.4 ③。
//!
//! 同理，`TeamRuntime` 的**配置注入**面（`SharedRuntime`）不在本批：core 的团队构造函数只在
//! `hierarchical*` 两处收 `Option<Arc<TeamRuntime>>`（测试注入缝），handoff 没有；且运行时配置
//! 由 `TeamConfig` 派生（见 core `default_runtime`），宿主没有必须自建运行时的场景。
//!
//! # JSON 边界协议（规范 §4）
//!
//! 全部入参/出参都是 JSON 字符串；句柄是 `number`（进程内自增 u64，与 B02 a5a server / B05 同口径）。
//! `TeamConfig` / 三种团队配置 / `AgentCard` / `TeamCard` / `ReActAgentConfig` /
//! `ModelClientConfig` / `ModelRequestConfig` 全带 serde 派生 ⇒ 直接 `from_str`；
//! 只有 provider 的**外层信封**（`kind` 分派 + 缺省常量回落）是手写解析（host 可测，见下）。

#![cfg_attr(not(target_env = "ohos"), allow(dead_code, unused_imports))]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActAgentConfig};
use openjiuwen_core::common::exception::{build_error_with_kv, BaseError, StatusCode};
use openjiuwen_core::models::{ModelClientConfig, ModelRequestConfig};
use openjiuwen_core::multi_agent::team_runtime::TeamRuntime;
use openjiuwen_core::multi_agent::teams::hierarchical_msgbus::p2p_ability_manager::DEFAULT_MAX_PARALLEL_SUB_AGENTS;
use openjiuwen_core::multi_agent::teams::hierarchical_msgbus::supervisor_agent::DEFAULT_MAX_ITERATIONS;
use openjiuwen_core::multi_agent::teams::hierarchical_tools::{
    HierarchicalTeamConfig as ToolsTeamConfig, HierarchicalToolsTeam,
};
use openjiuwen_core::multi_agent::teams::{
    HandoffTeam, HandoffTeamConfig, HierarchicalMsgbusTeam, HierarchicalTeamConfig, SupervisorAgent,
};
use openjiuwen_core::multi_agent::{AgentRef, BaseTeam, TeamCard, TeamConfig};

use crate::napi_error_codes::{
    ERR_MULTI_AGENT_BUSY, ERR_MULTI_AGENT_CREATE, ERR_MULTI_AGENT_HANDLE, ERR_MULTI_AGENT_PAYLOAD,
};

// ============================================================
// 团队成员提供者（= core `AgentFactory`）
// ============================================================

/// 与 core `agent_base::base_agent::AgentFactory` **同形**的类型别名（别名是透明的，故
/// `SupervisorAgent::create` 的返回值可直接落进这里）。napi 侧能写出这个类型表达式，
/// 是因为 `agents::BaseAgent` 可命名。
pub(crate) type Provider = Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync>;

/// 一名登记进团队的成员：卡 + 造实例的工厂 + （仅 `hierarchical_tools` 用）父 agent id。
#[derive(Clone)]
pub(crate) struct Member {
    pub(crate) card: AgentCard,
    pub(crate) provider: Provider,
    pub(crate) parent: Option<String>,
}

// ============================================================
// 团队说明书（句柄的真相之源）
// ============================================================

/// 团队的**种类配置**——三个变体各自持该种类的完整配置（**不是** `Option`：
/// 说明书在解析时就把它落成具体值，故 [`build_team`] 是全穷尽、不会 panic 的）。
pub(crate) enum KindConfig {
    Handoff(HandoffTeamConfig),
    Hierarchical(HierarchicalTeamConfig),
    Tools(ToolsTeamConfig),
}

impl KindConfig {
    /// 种类名（回给宿主 / 写日志用；与 `multiAgentCreate` 的 `kind` 取值一致）。
    pub(crate) fn name(&self) -> &'static str {
        match self {
            KindConfig::Handoff(_) => "handoff",
            KindConfig::Hierarchical(_) => "hierarchical",
            KindConfig::Tools(_) => "hierarchical_tools",
        }
    }

    /// 三种配置都**摊平**了同一份 `TeamConfig`（`#[serde(flatten)] base`）——这是
    /// [`multiAgentConfigure`](multi_agent_configure_cb) 的落点。
    pub(crate) fn base(&self) -> &TeamConfig {
        match self {
            KindConfig::Handoff(cfg) => &cfg.base,
            KindConfig::Hierarchical(cfg) => &cfg.base,
            KindConfig::Tools(cfg) => &cfg.base,
        }
    }

    pub(crate) fn base_mut(&mut self) -> &mut TeamConfig {
        match self {
            KindConfig::Handoff(cfg) => &mut cfg.base,
            KindConfig::Hierarchical(cfg) => &mut cfg.base,
            KindConfig::Tools(cfg) => &mut cfg.base,
        }
    }
}

impl Clone for KindConfig {
    fn clone(&self) -> Self {
        match self {
            KindConfig::Handoff(cfg) => KindConfig::Handoff(cfg.clone()),
            KindConfig::Hierarchical(cfg) => KindConfig::Hierarchical(cfg.clone()),
            KindConfig::Tools(cfg) => KindConfig::Tools(cfg.clone()),
        }
    }
}

/// 团队**说明书**：句柄登记表里那份不随执行变化的状态（执行只读它 / 只往里镜像成员变更）。
#[derive(Clone)]
pub(crate) struct TeamSpec {
    /// 种类 + 该种类的完整配置。
    pub(crate) kind: KindConfig,
    /// 队卡。**成员卡会被镜像进来**（`agent_cards`），故 `multiAgentGetCard` 直接序列化它。
    pub(crate) card: TeamCard,
    /// 成员（登记序 = core 卡里 `agent_cards` 的顺序 = handoff 的「首个成员即起始 agent」判据）。
    pub(crate) members: Vec<Member>,
    /// 订阅对（`agent_id`, `topic`）。流式执行重建实例时逐条重新应用。
    pub(crate) subscriptions: Vec<(String, String)>,
}

// ============================================================
// 活实例（三种具体团队类型的枚举）
// ============================================================

/// 活团队实例。持**具体类型**（不装箱成 `Box<dyn BaseTeam>`）——理由见模块注记
/// 「为什么是枚举而不是 `Box<dyn BaseTeam>`」。
pub(crate) enum LiveTeam {
    Handoff(HandoffTeam),
    Msgbus(HierarchicalMsgbusTeam),
    Tools(HierarchicalToolsTeam),
}

impl LiveTeam {
    /// trait 面视图（`card` / `config` / `list_agents` / `get_agent_card` / `remove_agent`
    /// / `subscribe` / `invoke` 都从这里走——这些 `core()` 转发方法三个具体类型都**没有**覆写）。
    pub(crate) fn as_base(&self) -> &dyn BaseTeam {
        match self {
            LiveTeam::Handoff(t) => t,
            LiveTeam::Msgbus(t) => t,
            LiveTeam::Tools(t) => t,
        }
    }

    pub(crate) fn as_base_mut(&mut self) -> &mut dyn BaseTeam {
        match self {
            LiveTeam::Handoff(t) => t,
            LiveTeam::Msgbus(t) => t,
            LiveTeam::Tools(t) => t,
        }
    }

    /// 它的运行时（三种类型都由 `TeamCore` 持有）。
    pub(crate) fn runtime(&self) -> Arc<TeamRuntime> {
        Arc::clone(self.as_base().runtime())
    }

    /// 装箱给 `BaseTeam::stream`（`self: Box<Self>`）用。
    pub(crate) fn into_boxed(self) -> Box<dyn BaseTeam> {
        match self {
            LiveTeam::Handoff(t) => Box::new(t),
            LiveTeam::Msgbus(t) => Box::new(t),
            LiveTeam::Tools(t) => Box::new(t),
        }
    }
}

/// 按说明书建**空**实例（**不**登记成员、**不**建订阅、**不**起总线——那是 [`materialize`]
/// 的后半段）。三个构造函数全带 serde 默认值，故本函数不会失败。
pub(crate) fn build_team(spec: &TeamSpec) -> LiveTeam {
    match &spec.kind {
        KindConfig::Handoff(cfg) => {
            LiveTeam::Handoff(HandoffTeam::new(spec.card.clone(), Some(cfg.clone())))
        }
        KindConfig::Hierarchical(cfg) => LiveTeam::Msgbus(HierarchicalMsgbusTeam::new(
            spec.card.clone(),
            cfg.clone(),
        )),
        KindConfig::Tools(cfg) => LiveTeam::Tools(HierarchicalToolsTeam::new(
            spec.card.clone(),
            cfg.clone(),
            None,
        )),
    }
}

/// 登记一名成员——**按种类分派到正确的那个 `add_agent`**（见模块注记；这是本层必须知道
/// 具体类型的唯一原因）。
pub(crate) async fn add_member(team: &mut LiveTeam, member: &Member) -> Result<(), BaseError> {
    match team {
        // 固有方法（非 trait）：除登记外还把 provider 记进 `self.agent_providers`。
        LiveTeam::Handoff(t) => {
            t.add_agent(member.card.clone(), member.provider.clone()).await
        }
        // 覆写了 trait 的两参版（监督者超时那一支）。
        LiveTeam::Msgbus(t) => {
            t.add_agent(member.card.clone(), member.provider.clone()).await
        }
        // 三参固有方法（带 `parent_agent_id`），trait 未覆写。
        LiveTeam::Tools(t) => {
            t.add_agent(
                member.card.clone(),
                member.provider.clone(),
                member.parent.as_deref(),
            )
            .await
        }
    }
}

/// 按说明书造一个**自足**的实例：建实例 → 逐个登记成员 → 逐条应用订阅。
///
/// 成员登记要全局 agent 注册表（`Runner::global()` 的 `ResourceMgr`）——没起 runner 时
/// 这里会原样透传 core 的 A 类错误。总线**不**在这里起：core 的 `send`/`publish` 自带
/// `ensure_started()`，执行面自动兜住（见模块注记「运行时起停」）。
pub(crate) async fn materialize(spec: &TeamSpec) -> Result<LiveTeam, BaseError> {
    let mut team = build_team(spec);
    for member in &spec.members {
        add_member(&mut team, member).await?;
    }
    for (agent_id, topic) in &spec.subscriptions {
        team.as_base().subscribe(agent_id, topic).await?;
    }
    Ok(team)
}

// ============================================================
// 句柄登记表
// ============================================================

/// 一个团队句柄：说明书 + 活实例 + 运行时。
pub(crate) struct TeamEntry {
    /// 说明书（`std::sync::Mutex`：只在栈帧内持锁，绝不跨 `await`）。
    pub(crate) spec: Mutex<TeamSpec>,
    /// 活实例（`tokio::sync::Mutex`：执行面跨 `await` 持锁，守卫须 `Send`）。
    pub(crate) live: tokio::sync::Mutex<LiveTeam>,
    /// 活实例的运行时（克隆出来的 `Arc`，故自省/通信面不必碰 `live` 锁）。
    pub(crate) runtime: Arc<TeamRuntime>,
}

impl TeamEntry {
    /// 说明书的快照（`multiAgentStream` 重建实例的输入）。
    pub(crate) fn spec_snapshot(&self) -> TeamSpec {
        self.spec
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

lazy_static::lazy_static! {
    /// handle → team. 进程级登记表（团队在 core 侧没有「按 id 取实例」的注册表可借）。
    static ref TEAM_REGISTRY: Mutex<HashMap<u64, Arc<TeamEntry>>> = Mutex::new(HashMap::new());
}

/// 单调句柄源。从 1 起（`0` 读作「没拿到句柄」）。
static NEXT_TEAM_ID: AtomicU64 = AtomicU64::new(1);

/// 登记一个团队，回句柄。
pub(crate) fn register_team(entry: TeamEntry) -> u64 {
    let handle = NEXT_TEAM_ID.fetch_add(1, Ordering::SeqCst);
    TEAM_REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(handle, Arc::new(entry));
    handle
}

/// 取句柄对应的条目（未登记 / 已销毁 ⇒ `None`）。
pub(crate) fn get_team_entry(handle: u64) -> Option<Arc<TeamEntry>> {
    TEAM_REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&handle)
        .cloned()
}

/// 摘掉一个句柄（幂等，同 a2a / mcp / workflow 的 remove 契约）。
pub(crate) fn remove_team(handle: u64) -> bool {
    TEAM_REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&handle)
        .is_some()
}

/// env 析构（规范 §8）：清空登记表。drop 每个 [`TeamEntry`] 即 drop 其活实例与运行时
/// ——团队里 agent 的 provider 闭包、总线的订阅表都在那一刻释放。**不可 `block_on`**。
pub(crate) fn clear_multi_agent_registry() -> usize {
    let mut guard = TEAM_REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let n = guard.len();
    guard.clear();
    n
}

// ============================================================
// 纯逻辑助手（host 可测；不引用 NAPI 符号）
// ============================================================

/// 把一次**成功**的 `add_agent` 镜像进说明书（`getCard` 与流式重建都以它为准）。
///
/// `TeamCore::add_agent` 会先查 `runtime.has_agent(id)` 撞名即跳过（返回 `Ok`），故这里
/// 也按 id 去重——镜像与 core 的卡表**逐条同序同形**。
pub(crate) fn mirror_added(spec: &mut TeamSpec, member: Member) {
    let id = member.card.id().to_string();
    if !spec.card.agent_cards.iter().any(|card| card.id() == id) {
        spec.card.agent_cards.push(member.card.clone());
    }
    if !spec.members.iter().any(|m| m.card.id() == id) {
        spec.members.push(member);
    }
}

/// 把一次 `remove_agent` 镜像进说明书（core 侧只摘运行时卡表与队卡，**不**动 ResourceMgr）。
pub(crate) fn mirror_removed(spec: &mut TeamSpec, agent_id: &str) {
    spec.card.agent_cards.retain(|card| card.id() != agent_id);
    spec.members.retain(|m| m.card.id() != agent_id);
}

/// 解析 `multiAgentCreate` 的 `configJson`。
///
/// ```json
/// { "kind": "handoff" | "hierarchical" | "hierarchical_tools",
///   "card": {"id","name","description","topic"?,"version"?,"tags"?},
///   "config": { …该种类的完整配置… } }
/// ```
///
/// * `handoff` —— `config` 可省（缺省即 core `HandoffTeamConfig::default()`）；
/// * `hierarchical` —— `config.supervisor_agent` **必填**（core 的配置项无缺省）；
/// * `hierarchical_tools` —— `config.root_agent` **必填**。
///
/// 其余键（含队卡里的 `agent_cards`）由 serde 的 `deny_unknown_fields` 语义决定：这三种
/// 配置都**没有**开 `deny_unknown_fields`，故多余键落在 `TeamConfig.extra` 里原样保留
/// （Python `extra="allow"` 的同形口径）。
pub(crate) fn parse_team_spec(raw: &str) -> Result<TeamSpec, String> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| format!("configJson is not valid JSON: {e}"))?;
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "`kind` is required".to_string())?;
    let card_value = value
        .get("card")
        .ok_or_else(|| "`card` is required".to_string())?;
    let card: TeamCard = serde_json::from_value(card_value.clone())
        .map_err(|e| format!("`card` is invalid (needs id/name/description): {e}"))?;
    let config_value = value.get("config");
    let kind_config = match kind {
        "handoff" => KindConfig::Handoff(match config_value {
            Some(cfg) => serde_json::from_value(cfg.clone())
                .map_err(|e| format!("handoff `config` is invalid: {e}"))?,
            None => HandoffTeamConfig::default(),
        }),
        "hierarchical" => {
            let Some(cfg) = config_value else {
                return Err(
                    "kind `hierarchical` requires `config.supervisor_agent`".to_string()
                );
            };
            KindConfig::Hierarchical(serde_json::from_value(cfg.clone()).map_err(|e| {
                format!("`config` is invalid (needs `supervisor_agent`): {e}")
            })?)
        }
        "hierarchical_tools" => {
            let Some(cfg) = config_value else {
                return Err("kind `hierarchical_tools` requires `config.root_agent`".to_string());
            };
            KindConfig::Tools(serde_json::from_value(cfg.clone())
                .map_err(|e| format!("`config` is invalid (needs `root_agent`): {e}"))?)
        }
        other => {
            return Err(format!(
                "unknown kind `{other}` (expected `handoff` | `hierarchical` | `hierarchical_tools`)"
            ))
        }
    };
    Ok(TeamSpec {
        kind: kind_config,
        card,
        members: Vec::new(),
        subscriptions: Vec::new(),
    })
}

/// 解析 `multiAgentAddAgent` 的 `providerJson`。
///
/// ```json
/// // kind=react —— 一个 ReAct agent；config 可省（缺省即 core 的默认配置）
/// { "kind": "react", "card": {…}, "config": {…ReActAgentConfig…},
///   "parentAgentId": "…"(仅 hierarchical_tools 用) }
///
/// // kind=supervisor —— 由 core 的 SupervisorAgent::create 现造 (卡, 工厂)
/// { "kind": "supervisor", "card": {…}, "agents": [{…}, …],
///   "modelClient": {…}, "modelRequest": {…}, "systemPrompt": "…",
///   "maxIterations": 5, "maxParallelSubAgents": 10 }
/// ```
///
/// `maxIterations` / `maxParallelSubAgents` 缺省取 core 的两个常量
/// （`DEFAULT_MAX_ITERATIONS` / `DEFAULT_MAX_PARALLEL_SUB_AGENTS`）。
pub(crate) fn parse_member_spec(raw: &str) -> Result<Member, String> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| format!("providerJson is not valid JSON: {e}"))?;
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "`kind` is required".to_string())?;
    let card_value = value
        .get("card")
        .ok_or_else(|| "`card` is required".to_string())?;
    let card: AgentCard = serde_json::from_value(card_value.clone())
        .map_err(|e| format!("`card` is invalid (needs id/name/description): {e}"))?;

    let parent = value
        .get("parentAgentId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string);

    match kind {
        "react" => {
            let config: Option<ReActAgentConfig> = match value.get("config") {
                Some(cfg) => Some(
                    serde_json::from_value(cfg.clone())
                        .map_err(|e| format!("`config` is not a ReActAgentConfig: {e}"))?,
                ),
                None => None,
            };
            let provider_card = card.clone();
            let provider: Provider = Arc::new(move || {
                let mut agent = ReActAgent::new(provider_card.clone());
                if let Some(config) = &config {
                    agent.configure(config.clone());
                }
                Box::new(agent)
            });
            Ok(Member {
                card,
                provider,
                parent,
            })
        }
        "supervisor" => {
            let agents_value = value
                .get("agents")
                .ok_or_else(|| "`agents` is required for kind `supervisor`".to_string())?;
            let agents: Vec<AgentCard> = serde_json::from_value(agents_value.clone())
                .map_err(|e| format!("`agents` must be a list of agent cards: {e}"))?;
            let model_client: ModelClientConfig = serde_json::from_value(
                value
                    .get("modelClient")
                    .ok_or_else(|| "`modelClient` is required for kind `supervisor`".to_string())?
                    .clone(),
            )
            .map_err(|e| format!("`modelClient` is invalid: {e}"))?;
            let model_request: ModelRequestConfig = serde_json::from_value(
                value
                    .get("modelRequest")
                    .ok_or_else(|| "`modelRequest` is required for kind `supervisor`".to_string())?
                    .clone(),
            )
            .map_err(|e| format!("`modelRequest` is invalid: {e}"))?;
            let system_prompt = value
                .get("systemPrompt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let max_iterations = value
                .get("maxIterations")
                .and_then(Value::as_u64)
                .map(|n| n as u32)
                .unwrap_or(DEFAULT_MAX_ITERATIONS);
            let max_parallel = value
                .get("maxParallelSubAgents")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(DEFAULT_MAX_PARALLEL_SUB_AGENTS);
            let (card, provider) = SupervisorAgent::create(
                agents,
                model_client,
                model_request,
                card,
                &system_prompt,
                max_iterations,
                max_parallel,
            )
            .map_err(|e| format!("supervisor provider could not be built: {e}"))?;
            Ok(Member {
                card,
                provider,
                parent: None,
            })
        }
        other => Err(format!(
            "unknown member kind `{other}` (expected `react` | `supervisor`)"
        )),
    }
}

/// 解析 `multiAgentConfigure` 的 `configJson`（一份 `TeamConfig`）。
pub(crate) fn parse_team_config(raw: &str) -> Result<TeamConfig, String> {
    serde_json::from_str(raw).map_err(|e| format!("configJson is not a TeamConfig: {e}"))
}

// ============================================================
// NAPI 回调（ohos-gated — 引用 libace_napi.z.so 符号）
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_multi_agent_surface {
#![allow(dead_code)]

use super::*;
use crate::napi_helpers::{
    extract_optional_string, extract_string, napi_error_json, napi_ok_json, napi_result_or_error,
    new_string,
};
use crate::{
    napi_callback_info, napi_env, napi_status, napi_value, NapiThreadsafeFunction,
    NAPI_AUTO_LENGTH,
};
use futures::StreamExt;
use std::os::raw::{c_char, c_void};

/// `napi_status::queue_full` (25) — 重试而不当致命错误（B02/B03/B05 同口径）。
const NAPI_STATUS_QUEUE_FULL: i32 = 25;

// ------------------------------------------------------------
// 参数/返回值小工具（与 B02/B03/B05 同形）
// ------------------------------------------------------------

unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    if crate::napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    ) != napi_status::ok
    {
        return 0;
    }
    argc
}

unsafe fn undefined(env: napi_env) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut out);
    out
}

/// Return an `i64` as an ArkTS `number`.
unsafe fn int64_value(env: napi_env, n: i64) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_int64(env, n, &mut out);
    out
}

/// Return a boolean as an ArkTS `number` (0/1) — the M2 boolean convention.
unsafe fn boolean_value(env: napi_env, b: bool) -> napi_value {
    int64_value(env, i64::from(b))
}

/// Read a `number` handle arg.
unsafe fn handle_arg(env: napi_env, value: napi_value) -> u64 {
    if value.is_null() {
        return 0;
    }
    let mut out: i64 = 0;
    let _ = crate::napi_get_value_int64(env, value, &mut out);
    out.max(0) as u64
}

/// An optional string positional arg.
unsafe fn opt_string(env: napi_env, argv: &[napi_value], idx: usize) -> Option<String> {
    argv.get(idx).and_then(|v| extract_optional_string(env, *v))
}

/// An optional `number` positional arg (`None` when absent / not a number).
unsafe fn opt_double(env: napi_env, argv: &[napi_value], idx: usize) -> Option<f64> {
    let value = argv.get(idx)?;
    if value.is_null() {
        return None;
    }
    let mut out: f64 = 0.0;
    if crate::napi_get_value_double(env, *value, &mut out) != napi_status::ok {
        return None;
    }
    Some(out)
}

/// The standard "started" ack (B03/B05 use the same shape).
unsafe fn started_ack(env: napi_env) -> napi_value {
    napi_ok_json(env, &json!({"result_type": "started"}))
}

/// A mutation face's success payload.
fn ok_payload() -> Value {
    json!({"result_type": "ok"})
}

/// Standard "handle not registered" error.
unsafe fn not_found(env: napi_env, handle: u64) -> napi_value {
    napi_error_json(
        env,
        &format!("multiAgent handle {handle} not found"),
        ERR_MULTI_AGENT_HANDLE,
    )
}

/// Standard "payload unusable" error.
unsafe fn payload_error(env: napi_env, message: &str) -> napi_value {
    napi_error_json(env, message, ERR_MULTI_AGENT_PAYLOAD)
}

/// A mutation face arrived while a run holds the team lock (B05's lock discipline:
/// rejected, never queued).
unsafe fn busy(env: napi_env, op: &str) -> napi_value {
    napi_error_json(
        env,
        &format!("{op}: a run is in flight on this team; the call is rejected until it settles"),
        ERR_MULTI_AGENT_BUSY,
    )
}

/// `TeamCore::send` / `TeamCore::publish` 的「查无此人」错误——**逐字复刻 core 的 A 类
/// 错误**（`StatusCode::AgentGroupAgentNotFound`），不做 B 类重编号（规范 §7.1）。
fn agent_not_found_dict(message: &str) -> Value {
    build_error_with_kv(
        StatusCode::AgentGroupAgentNotFound,
        "",
        &[("error_msg", Value::from(message))],
    )
    .to_dict()
}

/// Push an A-class error dict down a completion tsfn.
unsafe fn push_error(tsfn: SendPtr, error: &Value) {
    let payload = serde_json::to_string(error).unwrap_or_else(|_| "{}".to_string());
    push_string(tsfn, payload);
}

// ------------------------------------------------------------
// threadsafe-function plumbing (the B02/B03/B05 pattern, reused)
// ------------------------------------------------------------

/// A raw pointer moved across threads as an integer address.
#[derive(Copy, Clone)]
struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}
// `Sync` too: the drain closure captures it and the engine holds a `&mut` to
// that closure across an `await` (so `&SendPtr` must be `Send`).
unsafe impl Sync for SendPtr {}

/// An owning handle around a long-lived tsfn; releases it on drop.
struct OwnedTsfn(NapiThreadsafeFunction);

impl OwnedTsfn {
    fn raw(&self) -> SendPtr {
        SendPtr((self.0).0 as *mut c_void)
    }
}

impl Drop for OwnedTsfn {
    fn drop(&mut self) {
        // SAFETY: releasing a tsfn from any thread is legal. `release` mode
        // says "no further calls from this thread" and drains queued calls.
        unsafe {
            let _ = crate::napi_release_threadsafe_function(
                (self.0).0,
                crate::napi_threadsafe_function_release_mode::release,
            );
        }
    }
}

/// Create a long-lived tsfn wrapping an ArkTS callback
/// (`initial_thread_count = 1`, released by the owning [`OwnedTsfn`]'s `Drop`).
unsafe fn create_tsfn(
    env: napi_env,
    callback: napi_value,
    name: &str,
    call_js: crate::napi_threadsafe_function_call_js,
) -> Option<NapiThreadsafeFunction> {
    let mut async_resource_name: napi_value = std::ptr::null_mut();
    let c_name = std::ffi::CString::new(name).ok()?;
    let _ = crate::napi_create_string_utf8(
        env,
        c_name.as_ptr() as *const c_char,
        NAPI_AUTO_LENGTH,
        &mut async_resource_name,
    );
    let mut tsfn: crate::napi_threadsafe_function = std::ptr::null_mut();
    let st = crate::napi_create_threadsafe_function(
        env,
        callback,
        std::ptr::null_mut(),
        async_resource_name,
        0, // max_queue_size (unlimited)
        1, // initial_thread_count (this registration's lifetime)
        std::ptr::null_mut(),
        None, // thread_finalize_cb
        std::ptr::null_mut(),
        call_js,
        &mut tsfn,
    );
    (st == napi_status::ok).then_some(NapiThreadsafeFunction(tsfn))
}

/// Enqueue a heap payload; returns the raw status. Ownership transfers only on
/// `ok` (the `call_js_cb` frees it).
unsafe fn enqueue(tsfn: SendPtr, data: *mut c_void) -> napi_status {
    crate::napi_call_threadsafe_function(
        tsfn.0 as crate::napi_threadsafe_function,
        data,
        crate::napi_threadsafe_function_call_mode::nonblocking,
    )
}

/// Push a single owned string as one arg (a completion frame).
unsafe fn push_string(tsfn: SendPtr, payload: String) {
    let boxed = Box::new(payload);
    let ptr = Box::into_raw(boxed);
    if enqueue(tsfn, ptr as *mut c_void) != napi_status::ok {
        drop(Box::from_raw(ptr));
    }
}

/// Push one `(type, payloadJson)` frame (nonblocking). A closed queue frees the
/// box here so it cannot leak.
unsafe fn push_frame(tsfn: SendPtr, type_: &str, payload: &str) {
    let boxed: Box<[String; 2]> = Box::new([type_.to_string(), payload.to_string()]);
    let ptr = Box::into_raw(boxed);
    if enqueue(tsfn, ptr as *mut c_void) != napi_status::ok {
        drop(Box::from_raw(ptr));
    }
}

/// The completion tsfn `call_js_cb`: `onDone(resultJson)`.
unsafe extern "C" fn done_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let payload = Box::from_raw(data as *mut String);
    let argv = [new_string(env, &payload)];
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let _ = crate::napi_call_function(
        env,
        global,
        js_callback,
        argv.len(),
        argv.as_ptr(),
        &mut result,
    );
}

/// The stream tsfn `call_js_cb`: rebuilds `(type, payloadJson)` and calls ArkTS
/// `onChunk(type, payloadJson)` on the main thread.
unsafe extern "C" fn stream_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let frame = Box::from_raw(data as *mut [String; 2]);
    let argv = [new_string(env, &frame[0]), new_string(env, &frame[1])];
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let _ = crate::napi_call_function(
        env,
        global,
        js_callback,
        argv.len(),
        argv.as_ptr(),
        &mut result,
    );
}

// ============================================================
// 句柄生命周期（7）
// ============================================================

/// `multiAgentCreate(configJson) -> number`.
///
/// 解析说明书 → **立刻**按说明书materialize 一个空实例（登记表里的活实例从此不缺席，
/// `Start`/`IsRunning` 等面才有稳定的运行时可用）→ 回句柄。
pub unsafe extern "C" fn multi_agent_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "multiAgentCreate requires (configJson)");
    }
    let raw = extract_string(env, argv[0]);
    let spec = match parse_team_spec(&raw) {
        Ok(spec) => spec,
        Err(e) => return payload_error(env, &format!("multiAgentCreate: {e}")),
    };
    // 空说明书 ⇒ `materialize` 的 await 分支一次都不会进（不会触宿主回调），故
    // `block_on` 立即完成。构造本身要全局 agent 注册表？不要——登记在 addAgent 时发生。
    let live = match crate::TOKIO_RUNTIME.block_on(materialize(&spec)) {
        Ok(live) => live,
        Err(e) => return napi_result_or_error(env, Err(e)),
    };
    let runtime = live.runtime();
    let handle = register_team(TeamEntry {
        spec: Mutex::new(spec),
        live: tokio::sync::Mutex::new(live),
        runtime,
    });
    int64_value(env, handle as i64)
}

/// `multiAgentDestroy(handle) -> void`. Idempotent.
pub unsafe extern "C" fn multi_agent_destroy_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        remove_team(handle_arg(env, argv[0]));
    }
    undefined(env)
}

/// `multiAgentGetCard(handle) -> string`. 队卡 JSON（含成员卡镜像）。
pub unsafe extern "C" fn multi_agent_get_card_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "multiAgentGetCard requires (handle)");
    }
    let handle = handle_arg(env, argv[0]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let spec = entry.spec_snapshot();
    let json = serde_json::to_string(&spec.card).unwrap_or_else(|_| "{}".to_string());
    new_string(env, &json)
}

/// `multiAgentConfigure(handle, configJson) -> string`.
///
/// 换的是**基础 `TeamConfig`**（core `BaseTeam::configure` 的那一份）：活实例与说明书同时更新，
/// 故流式重建后仍是新配置。**种类专属**的旋钮（handoff 的编排配置、msgbus 的监督者/超时、
/// tools 的入口 agent）是构造期定的，本面**不**改——与 core 的既有口径一致
/// （`HierarchicalTeam` 换配置**不**重指 `_root_agent_id`，见其差异 6）。
pub unsafe extern "C" fn multi_agent_configure_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "multiAgentConfigure requires (handle, configJson)");
    }
    let handle = handle_arg(env, argv[0]);
    let raw = extract_string(env, argv[1]);
    let config = match parse_team_config(&raw) {
        Ok(config) => config,
        Err(e) => return payload_error(env, &format!("multiAgentConfigure: {e}")),
    };
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let mut guard = match entry.live.try_lock() {
        Ok(guard) => guard,
        Err(_) => return busy(env, "multiAgentConfigure"),
    };
    // `BaseTeam::configure` 是同步方法——不 `block_on`，只碰实例与说明书。
    guard.as_base_mut().configure(config.clone());
    entry
        .spec
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .kind
        .base_mut()
        .clone_from(&config);
    napi_ok_json(env, &ok_payload())
}

/// `multiAgentStart(handle) -> string`. 起运行时总线（执行面本就会自动起，见模块注记）。
pub unsafe extern "C" fn multi_agent_start_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "multiAgentStart requires (handle)");
    }
    let handle = handle_arg(env, argv[0]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    // 起总线只碰运行时（不回调宿主）⇒ 同步面 `block_on` 安全；不必碰 live 锁。
    crate::TOKIO_RUNTIME.block_on(entry.runtime.start());
    napi_ok_json(env, &ok_payload())
}

/// `multiAgentStop(handle) -> string`. 停运行时总线。
pub unsafe extern "C" fn multi_agent_stop_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "multiAgentStop requires (handle)");
    }
    let handle = handle_arg(env, argv[0]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    crate::TOKIO_RUNTIME.block_on(entry.runtime.stop());
    napi_ok_json(env, &ok_payload())
}

/// `multiAgentIsRunning(handle) -> number` (0/1, M2 口径：拿不到句柄即 0).
pub unsafe extern "C" fn multi_agent_is_running_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return boolean_value(env, false);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(entry) = get_team_entry(handle) else {
        return boolean_value(env, false);
    };
    boolean_value(env, entry.runtime.is_running())
}

// ============================================================
// 成员（5）
// ============================================================

/// `multiAgentAddAgent(handle, providerJson) -> string`.
///
/// `providerJson` 见 [`parse_member_spec`]。失败时**透传 core 的 A 类错误**
/// （没起 runner 的 `Runner.resource_mgr not available`、超 `max_agents` 的
/// `AgentGroupAddRuntimeError` 等），不重编号。
pub unsafe extern "C" fn multi_agent_add_agent_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "multiAgentAddAgent requires (handle, providerJson)");
    }
    let handle = handle_arg(env, argv[0]);
    let raw = extract_string(env, argv[1]);
    let member = match parse_member_spec(&raw) {
        Ok(member) => member,
        Err(e) => return payload_error(env, &format!("multiAgentAddAgent: {e}")),
    };
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let mut guard = match entry.live.try_lock() {
        Ok(guard) => guard,
        Err(_) => return busy(env, "multiAgentAddAgent"),
    };
    // 登记只走全局 agent 注册表的短临界区（core 从不在持写锁时等宿主回调）⇒ 同步
    // `block_on` 安全（同 B06 的判据）。
    let outcome = match crate::TOKIO_RUNTIME.block_on(add_member(&mut guard, &member)) {
        Ok(()) => Ok(ok_payload()),
        Err(e) => Err(e),
    };
    drop(guard);
    if outcome.is_ok() {
        // 只有真登记成功才镜像（core 撞名跳过也算成功——镜像同样按 id 去重）。
        mirror_added(
            &mut entry
                .spec
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            member,
        );
    }
    napi_result_or_error(env, outcome)
}

/// `multiAgentRemoveAgent(handle, agentId) -> string`. 幂等（core 侧「查无此人」即无操作）。
pub unsafe extern "C" fn multi_agent_remove_agent_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "multiAgentRemoveAgent requires (handle, agentId)");
    }
    let handle = handle_arg(env, argv[0]);
    let agent_id = extract_string(env, argv[1]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let mut guard = match entry.live.try_lock() {
        Ok(guard) => guard,
        Err(_) => return busy(env, "multiAgentRemoveAgent"),
    };
    // 同步方法（`runtime.unregister_agent` + 队卡 retain），不 `block_on`。
    guard.as_base_mut().remove_agent(AgentRef::Id(&agent_id));
    drop(guard);
    mirror_removed(
        &mut entry
            .spec
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
        &agent_id,
    );
    napi_ok_json(env, &ok_payload())
}

/// `multiAgentListAgents(handle) -> string`. 成员 id 的 JSON 数组
/// （= `TeamCore::list_agents` = 运行时卡表的 id；handoff 跑过之后的内部端点
/// `__handoff_ep_*` 也在其中——这正是 core 的口径）。
pub unsafe extern "C" fn multi_agent_list_agents_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "multiAgentListAgents requires (handle)");
    }
    let handle = handle_arg(env, argv[0]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    napi_ok_json(env, &json!(entry.runtime.list_agents()))
}

/// `multiAgentGetAgentCount(handle) -> number`.
pub unsafe extern "C" fn multi_agent_get_agent_count_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return int64_value(env, 0);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(entry) = get_team_entry(handle) else {
        return int64_value(env, 0);
    };
    int64_value(env, entry.runtime.get_agent_count() as i64)
}

/// `multiAgentGetAgentCard(handle, agentId) -> string`. 成员卡 JSON；查无此人即 `{}`。
pub unsafe extern "C" fn multi_agent_get_agent_card_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "multiAgentGetAgentCard requires (handle, agentId)");
    }
    let handle = handle_arg(env, argv[0]);
    let agent_id = extract_string(env, argv[1]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let json = match entry.runtime.get_agent_card(&agent_id) {
        Some(card) => serde_json::to_string(&card).unwrap_or_else(|_| "{}".to_string()),
        None => "{}".to_string(),
    };
    new_string(env, &json)
}

// ============================================================
// 执行（2 + 1）——form A：spawn 后立即返回
// ============================================================

/// `multiAgentInvokeAsync(handle, messageJson, onDone) -> string`.
///
/// 在活实例上跑一轮 `invoke`（**跨轮持 `live` 锁**，故期间的成员/配置变更面报 120602），
/// `onDone(resultJson)` 恰好一次：成功是结果 JSON，失败是 A 类错误字典。
pub unsafe extern "C" fn multi_agent_invoke_async_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return payload_error(env, "multiAgentInvokeAsync requires (handle, messageJson, onDone)");
    }
    let handle = handle_arg(env, argv[0]);
    let raw = extract_string(env, argv[1]);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(e) => return payload_error(env, &format!("multiAgentInvokeAsync: messageJson is invalid: {e}")),
    };
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let Some(tsfn) = create_tsfn(
        env,
        argv[2],
        "openjiuwen_multi_agent_invoke_done",
        done_call_js_cb,
    ) else {
        return napi_error_json(
            env,
            "failed to create the completion callback (threadsafe function)",
            ERR_MULTI_AGENT_CREATE,
        );
    };
    let guard = OwnedTsfn(tsfn);
    let tsfn = guard.raw();
    crate::TOKIO_RUNTIME.spawn(async move {
        let result = {
            let mut team = entry.live.lock().await;
            team.as_base_mut().invoke(message, None).await
        };
        let payload = match result {
            Ok(value) => serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string()),
            Err(e) => serde_json::to_string(&e.to_dict()).unwrap_or_else(|_| "{}".to_string()),
        };
        unsafe {
            push_string(tsfn, payload);
        }
        // `guard` drops here — releases the tsfn after the completion call.
    });
    started_ack(env)
}

/// `multiAgentStream(handle, messageJson, onChunk) -> string`.
///
/// 照说明书**重建一个临时实例**来跑这条流（core 的 `stream` 吃掉实例，见模块注记），
/// 活实例与 `live` 锁都不受影响——故同一句柄可并发跑多条流。帧协议见模块注记。
pub unsafe extern "C" fn multi_agent_stream_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return payload_error(env, "multiAgentStream requires (handle, messageJson, onChunk)");
    }
    let handle = handle_arg(env, argv[0]);
    let raw = extract_string(env, argv[1]);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(e) => {
            return payload_error(
                env,
                &format!("multiAgentStream: messageJson is invalid: {e}"),
            )
        }
    };
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let Some(tsfn) = create_tsfn(
        env,
        argv[2],
        "openjiuwen_multi_agent_stream",
        stream_call_js_cb,
    ) else {
        return napi_error_json(
            env,
            "failed to create the stream callback (threadsafe function)",
            ERR_MULTI_AGENT_CREATE,
        );
    };
    let spec = entry.spec_snapshot();
    let guard = OwnedTsfn(tsfn);
    let tsfn = guard.raw();
    crate::TOKIO_RUNTIME.spawn(async move {
        let team = match materialize(&spec).await {
            Ok(team) => team,
            Err(e) => {
                // 重建失败（多半是成员登记拿不到全局 agent 注册表）⇒ 一帧错误帧收尾，
                // 帧协议没有别的错误信道。
                let payload = serde_json::to_string(&e.to_dict()).unwrap_or_else(|_| "{}".to_string());
                unsafe {
                    push_frame(tsfn, "stream_error", &payload);
                    push_frame(tsfn, "stream_end", "{}");
                }
                return;
            }
        };
        let mut frames = team.into_boxed().stream(message, None);
        while let Some(frame) = frames.next().await {
            let type_ = frame
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let payload = frame
                .get("payload")
                .map(|value| value.to_string())
                .unwrap_or_else(|| "{}".to_string());
            unsafe {
                push_frame(tsfn, &type_, &payload);
            }
        }
        unsafe {
            push_frame(tsfn, "stream_end", "{}");
        }
        // `guard` drops here — releases the tsfn after the terminal frame.
    });
    started_ack(env)
}

/// `multiAgentSendAsync(handle, messageJson, recipient, sender, sessionId?,
/// timeoutSecs?, onDone) -> string`.
///
/// 队内 P2P：**等收件人跑完**（会回调宿主）⇒ 只能 form A。语义与
/// `TeamCore::send` 逐条对齐（查发件人、查收件人、时限落到总线的 P2P 超时）。
pub unsafe extern "C" fn multi_agent_send_async_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 7] = [std::ptr::null_mut(); 7];
    let argc = read_args(env, info, &mut argv);
    if argc < 5 {
        return payload_error(
            env,
            "multiAgentSendAsync requires (handle, messageJson, recipient, sender, sessionId?, timeoutSecs?, onDone)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let raw = extract_string(env, argv[1]);
    let recipient = extract_string(env, argv[2]);
    let sender = extract_string(env, argv[3]);
    let session_id = opt_string(env, &argv, 4);
    let timeout = opt_double(env, &argv, 5);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(e) => {
            return payload_error(
                env,
                &format!("multiAgentSendAsync: messageJson is invalid: {e}"),
            )
        }
    };
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    // 回调是最后一个实参：`timeoutSecs` 给了就给了第 6 位，故取 `argc - 1`。
    let callback_index = argc - 1;
    let Some(tsfn) = create_tsfn(
        env,
        argv[callback_index],
        "openjiuwen_multi_agent_send_done",
        done_call_js_cb,
    ) else {
        return napi_error_json(
            env,
            "failed to create the completion callback (threadsafe function)",
            ERR_MULTI_AGENT_CREATE,
        );
    };
    let runtime = Arc::clone(&entry.runtime);
    let guard = OwnedTsfn(tsfn);
    let tsfn = guard.raw();
    crate::TOKIO_RUNTIME.spawn(async move {
        // `TeamCore::send` 的两道检查，逐字复刻（否则与 core 的语义分叉）。
        if !runtime.has_agent(&sender) {
            unsafe {
                push_error(
                    tsfn,
                    &agent_not_found_dict(&format!("Sender '{sender}' not found in the team")),
                );
            }
            return;
        }
        if !runtime.has_agent(&recipient) {
            unsafe {
                push_error(
                    tsfn,
                    &agent_not_found_dict(&format!("Recipient '{recipient}' not found in the team")),
                );
            }
            return;
        }
        let result = runtime
            .send(message, &recipient, &sender, session_id.as_deref(), timeout)
            .await;
        let payload = match result {
            Ok(value) => serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string()),
            Err(e) => serde_json::to_string(&e.to_dict()).unwrap_or_else(|_| "{}".to_string()),
        };
        unsafe {
            push_string(tsfn, payload);
        }
        // `guard` drops here.
    });
    started_ack(env)
}

/// `multiAgentPublish(handle, messageJson, topicId, sender, sessionId?) -> string`.
///
/// 队内主题发布——**同步面**：core 的 `publish` 只入队就返回（订阅方的执行在总线消费者
/// 任务里继续），整条 await 链不触宿主回调 ⇒ 同步 `block_on` 安全（见模块注记）。
pub unsafe extern "C" fn multi_agent_publish_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 5] = [std::ptr::null_mut(); 5];
    let argc = read_args(env, info, &mut argv);
    if argc < 4 {
        return payload_error(
            env,
            "multiAgentPublish requires (handle, messageJson, topicId, sender, sessionId?)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let raw = extract_string(env, argv[1]);
    let topic_id = extract_string(env, argv[2]);
    let sender = extract_string(env, argv[3]);
    let session_id = opt_string(env, &argv, 4);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(e) => {
            return payload_error(
                env,
                &format!("multiAgentPublish: messageJson is invalid: {e}"),
            )
        }
    };
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let runtime = Arc::clone(&entry.runtime);
    if !runtime.has_agent(&sender) {
        return napi_ok_json(
            env,
            &agent_not_found_dict(&format!("Sender '{sender}' not found in the team")),
        );
    }
    let result = crate::TOKIO_RUNTIME
        .block_on(runtime.publish(message, &topic_id, &sender, session_id.as_deref()));
    napi_result_or_error(env, result.map(|_| ok_payload()))
}

// ============================================================
// 订阅（6）
// ============================================================

/// `multiAgentSubscribe(handle, agentId, topic) -> string`.
pub unsafe extern "C" fn multi_agent_subscribe_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return payload_error(env, "multiAgentSubscribe requires (handle, agentId, topic)");
    }
    let handle = handle_arg(env, argv[0]);
    let agent_id = extract_string(env, argv[1]);
    let topic = extract_string(env, argv[2]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    // 订阅表插入不触宿主回调 ⇒ 同步 `block_on` 安全；只碰运行时，不碰 live 锁。
    let result = crate::TOKIO_RUNTIME.block_on(entry.runtime.subscribe(&agent_id, &topic));
    match result {
        Ok(()) => {
            let mut spec = entry
                .spec
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !spec
                .subscriptions
                .iter()
                .any(|(id, t)| id == &agent_id && t == &topic)
            {
                spec.subscriptions.push((agent_id, topic));
            }
            drop(spec);
            napi_ok_json(env, &ok_payload())
        }
        Err(e) => napi_result_or_error(env, Err(e)),
    }
}

/// `multiAgentUnsubscribe(handle, agentId, topic) -> string`.
pub unsafe extern "C" fn multi_agent_unsubscribe_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return payload_error(env, "multiAgentUnsubscribe requires (handle, agentId, topic)");
    }
    let handle = handle_arg(env, argv[0]);
    let agent_id = extract_string(env, argv[1]);
    let topic = extract_string(env, argv[2]);
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    let result = crate::TOKIO_RUNTIME.block_on(entry.runtime.unsubscribe(&agent_id, &topic));
    match result {
        Ok(()) => {
            let mut spec = entry
                .spec
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            spec.subscriptions
                .retain(|(id, t)| !(id == &agent_id && t == &topic));
            drop(spec);
            napi_ok_json(env, &ok_payload())
        }
        Err(e) => napi_result_or_error(env, Err(e)),
    }
}

/// `multiAgentListSubscriptions(handle, agentId?) -> string`. 订阅状态 JSON
/// （不给 `agentId` 就是全部；形状同 core `TeamRuntime::list_subscriptions`）。
pub unsafe extern "C" fn multi_agent_list_subscriptions_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "multiAgentListSubscriptions requires (handle, agentId?)");
    }
    let handle = handle_arg(env, argv[0]);
    let agent_id = opt_string(env, &argv, 1).filter(|id| !id.is_empty());
    let Some(entry) = get_team_entry(handle) else {
        return not_found(env, handle);
    };
    napi_ok_json(
        env,
        &entry.runtime.list_subscriptions(agent_id.as_deref()),
    )
}

/// `multiAgentGetSubscriptionCount(handle) -> number`.
pub unsafe extern "C" fn multi_agent_get_subscription_count_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return int64_value(env, 0);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(entry) = get_team_entry(handle) else {
        return int64_value(env, 0);
    };
    int64_value(env, entry.runtime.get_subscription_count() as i64)
}
} // end mod napi_multi_agent_surface (ohos-gated)

/// The property descriptor table for the 20 B07 methods.
#[cfg(target_env = "ohos")]
pub fn multi_agent_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }

    use napi_multi_agent_surface as s;

    vec![
        // 句柄生命周期（7）
        method!("multiAgentCreate", s::multi_agent_create_cb),
        method!("multiAgentDestroy", s::multi_agent_destroy_cb),
        method!("multiAgentGetCard", s::multi_agent_get_card_cb),
        method!("multiAgentConfigure", s::multi_agent_configure_cb),
        method!("multiAgentStart", s::multi_agent_start_cb),
        method!("multiAgentStop", s::multi_agent_stop_cb),
        method!("multiAgentIsRunning", s::multi_agent_is_running_cb),
        // 成员（5）
        method!("multiAgentAddAgent", s::multi_agent_add_agent_cb),
        method!("multiAgentRemoveAgent", s::multi_agent_remove_agent_cb),
        method!("multiAgentListAgents", s::multi_agent_list_agents_cb),
        method!("multiAgentGetAgentCount", s::multi_agent_get_agent_count_cb),
        method!("multiAgentGetAgentCard", s::multi_agent_get_agent_card_cb),
        // 执行（3）
        method!("multiAgentInvokeAsync", s::multi_agent_invoke_async_cb),
        method!("multiAgentStream", s::multi_agent_stream_cb),
        method!("multiAgentSendAsync", s::multi_agent_send_async_cb),
        method!("multiAgentPublish", s::multi_agent_publish_cb),
        // 订阅（4）
        method!("multiAgentSubscribe", s::multi_agent_subscribe_cb),
        method!("multiAgentUnsubscribe", s::multi_agent_unsubscribe_cb),
        method!(
            "multiAgentListSubscriptions",
            s::multi_agent_list_subscriptions_cb
        ),
        method!(
            "multiAgentGetSubscriptionCount",
            s::multi_agent_get_subscription_count_cb
        ),
    ]
}

// ============================================================
// Host tests — pure logic only (no NAPI symbols).
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    // Raw literals below stay SINGLE-LINE: the naming gate's `#[cfg(test)]`
    // block-skipper tracks string state per line, so a multi-line raw string
    // would desync its brace accounting.

    fn base_card_json(id: &str) -> String {
        format!(r#"{{"id":"{id}","name":"N{id}","description":"D{id}"}}"#)
    }

    fn handoff_spec_json() -> String {
        format!(
            r#"{{"kind":"handoff","card":{},"config":{{"max_agents":4,"handoff":{{}}}}}}"#,
            base_card_json("team1")
        )
    }

    #[test]
    fn create_reads_a_handoff_spec_and_defaults_its_config() {
        let spec = parse_team_spec(&handoff_spec_json()).expect("handoff spec parses");
        assert_eq!(spec.kind.name(), "handoff");
        assert_eq!(spec.card.id(), "team1");
        assert_eq!(spec.kind.base().max_agents, 4);
        assert!(spec.members.is_empty());
        assert!(spec.subscriptions.is_empty());
        // `config` 省略也要能建（core 有 Default）。
        let minimal = format!(r#"{{"kind":"handoff","card":{}}}"#, base_card_json("t2"));
        let spec = parse_team_spec(&minimal).expect("handoff without config parses");
        assert_eq!(spec.kind.base().max_agents, TeamConfig::default().max_agents);
    }

    #[test]
    fn create_requires_the_kind_specific_config() {
        let no_config = format!(r#"{{"kind":"hierarchical","card":{}}}"#, base_card_json("t"));
        assert!(parse_team_spec(&no_config).is_err());
        let no_config = format!(
            r#"{{"kind":"hierarchical_tools","card":{}}}"#,
            base_card_json("t")
        );
        assert!(parse_team_spec(&no_config).is_err());
        // 给了监督者卡就能过。
        let with_supervisor = format!(
            r#"{{"kind":"hierarchical","card":{},"config":{{"supervisor_agent":{}}}}}"#,
            base_card_json("t"),
            base_card_json("sup")
        );
        let spec = parse_team_spec(&with_supervisor).expect("supervisor card is enough");
        assert_eq!(spec.kind.name(), "hierarchical");
    }

    #[test]
    fn create_rejects_unknown_kinds_and_bad_json() {
        let unknown = format!(r#"{{"kind":"nope","card":{}}}"#, base_card_json("t"));
        let err = match parse_team_spec(&unknown) {
            Err(e) => e,
            Ok(_) => panic!("unknown kind must be rejected"),
        };
        assert!(err.contains("unknown kind"), "unexpected message: {err}");
        assert!(parse_team_spec("{").is_err());
        assert!(parse_team_spec(r#"{"kind":"handoff"}"#).is_err());
    }

    #[test]
    fn member_spec_builds_a_react_provider() {
        let raw = format!(
            r#"{{"kind":"react","card":{},"parentAgentId":"root"}}"#,
            base_card_json("a1")
        );
        let member = parse_member_spec(&raw).expect("react member parses");
        assert_eq!(member.card.id(), "a1");
        assert_eq!(member.parent.as_deref(), Some("root"));
        // provider 可调用，且造出的实例带同一张卡。
        let agent = (member.provider)();
        assert_eq!(agent.card().id(), "a1");
    }

    #[test]
    fn member_spec_accepts_a_react_config_and_rejects_an_unknown_kind() {
        let raw = format!(
            r#"{{"kind":"react","card":{},"config":{{"model":"m1"}}}}"#,
            base_card_json("a2")
        );
        let member = parse_member_spec(&raw).expect("react member with config parses");
        assert_eq!((member.provider)().card().id(), "a2");
        let unknown = format!(r#"{{"kind":"nope","card":{}}}"#, base_card_json("a3"));
        assert!(parse_member_spec(&unknown).is_err());
        // supervisor 少了 agents / modelClient 必须报错而不是静默造错东西。
        let raw = format!(r#"{{"kind":"supervisor","card":{}}}"#, base_card_json("s1"));
        assert!(parse_member_spec(&raw).is_err());
    }

    #[test]
    fn configure_parses_a_team_config() {
        let config = parse_team_config(r#"{"max_agents":9,"message_timeout":12.5}"#)
            .expect("team config parses");
        assert_eq!(config.max_agents, 9);
        assert_eq!(config.message_timeout, 12.5);
        assert!(parse_team_config("[]").is_err());
    }

    #[test]
    fn mirror_added_dedupes_by_card_id_and_remove_is_idempotent() {
        let mut spec = parse_team_spec(&handoff_spec_json()).expect("spec parses");
        let member = parse_member_spec(&format!(
            r#"{{"kind":"react","card":{}}}"#,
            base_card_json("a1")
        ))
        .expect("member parses");
        mirror_added(&mut spec, member.clone());
        mirror_added(&mut spec, member);
        assert_eq!(spec.members.len(), 1, "a repeated id must not be re-added");
        assert_eq!(spec.card.agent_cards.len(), 1);
        mirror_removed(&mut spec, "a1");
        assert!(spec.members.is_empty());
        assert!(spec.card.agent_cards.is_empty());
        mirror_removed(&mut spec, "a1"); // 幂等
        // 配置面写回的是同一份 base。
        spec.kind.base_mut().max_agents = 77;
        assert_eq!(spec.kind.base().max_agents, 77);
    }

    #[test]
    fn registry_round_trips_and_clear_is_idempotent() {
        let before = clear_multi_agent_registry();
        let spec = parse_team_spec(&handoff_spec_json()).expect("spec parses");
        let live = build_team(&spec);
        let runtime = live.runtime();
        let handle = register_team(TeamEntry {
            spec: Mutex::new(spec),
            live: tokio::sync::Mutex::new(live),
            runtime,
        });
        assert!(get_team_entry(handle).is_some());
        assert_eq!(get_team_entry(handle).expect("entry").spec_snapshot().card.id(), "team1");
        assert!(remove_team(handle));
        assert!(get_team_entry(handle).is_none());
        assert!(!remove_team(handle));
        assert_eq!(clear_multi_agent_registry() + before, before);
    }
}
