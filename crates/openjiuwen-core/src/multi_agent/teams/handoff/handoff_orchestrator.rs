//! `HandoffOrchestrator` — `HandoffTeam` 的**每会话**运行时协调器（M17）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.handoff_orchestrator`
//! （`handoff_orchestrator.py`，161 行）：记转手次数与当前 agent、裁定"这一跳
//! 允不允许"、把最终结果/失败交给完成单元，并按会话存档以支持中断续跑。
//! `HandoffTeam`（M18）每次调用建一个，团队循环 `await` 完成单元，而各容器
//! agent 通过注册表拿同一个编排器来递结果（Python `_coordinator_registry`）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HandoffOrchestrator(start_agent_id, registered_agents, config=None)` | [`HandoffOrchestrator::new`] | 见差异 1、4、8 |
//! | `build_route_graph(agents, routes)`（`@staticmethod`） | [`HandoffOrchestrator::build_route_graph`] | 关联函数，见差异 7 |
//! | `await request_handoff(target_id, reason=None)` | [`HandoffOrchestrator::request_handoff`] | `async fn` |
//! | `await complete(result)` / `await error(exception)` | [`HandoffOrchestrator::complete`] / [`HandoffOrchestrator::error`] | 同步方法，见差异 3 |
//! | `save_to_session(session)` | [`HandoffOrchestrator::save_to_session`] | 形参收窄为 [`SessionApi`]，见差异 5 |
//! | `restore_from_session(session, start_agent_id, registered_agents, config=None)`（`@classmethod`） | [`HandoffOrchestrator::restore_from_session`] | 同参序，见差异 5、6、7 |
//! | `done_future` 属性 | [`HandoffOrchestrator::completion`] → [`HandoffCompletion`] | `asyncio.Future` 的替身，见差异 1 |
//! | `handoff_count` / `current_agent_id` 属性 | 同名方法 | `current_agent_id()` 返回 `String`，见差异 4 |
//! | `COORDINATOR_STATE_KEY` / `HANDOFF_HISTORY_KEY` | 同名常量 | 后者 M18 用 |
//!
//! # 与 Python 的差异
//!
//! 1. **`asyncio.Future` → 完成单元 [`HandoffCompletion`]**：Python 的
//!    `done_future` 是**惰性**创建的 `asyncio.Future`（首次访问时绑当前 loop），
//!    `set_result` / `set_exception` 首次写入生效、`.done()` 查状态、
//!    `.result()` 在失败时抛异常。Rust 无同构物（方案 §7 项 12：一律**构造期
//!    创建**），改用一条 `tokio::sync::watch` 通道承载 `Option<HandoffOutcome>`：
//!    首次写入由 `send_if_modified` 原子判定（[`HandoffCompletion::complete`] /
//!    [`HandoffCompletion::error`] 返回 `bool` = 是否写入生效，把 Python
//!    `if not done_future.done()` 这条判据外显），[`HandoffCompletion::is_done`]
//!    对应 `.done()`，[`HandoffCompletion::outcome`] 对应 `.result()`，
//!    [`HandoffCompletion::wait`] 对应 `await done_future`（多等待者安全）。
//!    失败分支持 `Arc<BaseError>`：`BaseError` **不是 `Clone`**
//!    （内含 `Box<dyn Error + Send + Sync>`），故以共享句柄交还，M18 需要
//!    把它折算成自己的错误时读 `status()` / `message()`。
//! 2. **终止条件统一 async**（方案 §7 项 8）：Python 的
//!    `asyncio.iscoroutine(result)` 是运行期判定，Rust 无对应；判据类型取
//!    [`TerminationCondition`]，同步谓词走
//!    [`HandoffConfig::with_sync_termination_condition`] 包一层。
//! 3. **`complete` / `error` 记同步方法**：Python 侧是 `async def`，但函数体
//!    里没有任何 `await`（只是往 future 写一次），Rust 记为同步；只有
//!    `request_handoff` 因终止条件 async 而保留 `async`。
//! 4. **共享可变状态**：Python 编排器被团队循环与容器 agent 共用并直接改字段；
//!    Rust 用 `Mutex<CoordinatorState>` 内部可变 + 全部 `&self` 方法（**不持锁
//!    跨 `await`**），属性访问器 `current_agent_id()` 从锁里克隆出 `String`。
//! 5. **session 形参收窄为 [`SessionApi`]**：Python 是鸭子类型（用例里直接塞
//!    `MagicMock`）；Rust 走 session 域的 `SessionApi`（`get_state` /
//!    `update_state`）。注：M18 的 `TeamSession` 尚未实现该 trait（其
//!    `update_state` 是固有方法、签名不同），M18 需一层薄适配。
//! 6. **快照残缺时**：Python `snapshot["current_agent_id"]` 缺键抛 `KeyError`；
//!    Rust 记 `log::warn!` 并保留起点状态（Python 的 `if snapshot:` 真值语义
//!    照抄：空字典视为无快照）。
//! 7. **关联函数**：Python 的 `@staticmethod` / `@classmethod` 在 Rust 无对应
//!    概念，`build_route_graph` / `restore_from_session` 都记关联函数
//!    （无 `self`）——调用形态本身即见证。
//! 8. **`reason` 形参**：Python 的 `request_handoff(reason=...)` 在函数体内
//!    **从未被使用**（四处日志都不含它），Rust 保留同形参并加 `_` 前缀。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）；依赖 `session`（第 2 层的
//! `SessionApi`）、`common` 与同模块的 `handoff_config`。

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use tokio::sync::watch;

use crate::common::exception::BaseError;
use crate::multi_agent::teams::handoff::handoff_config::{
    HandoffConfig, HandoffRoute, TerminationCondition, DEFAULT_MAX_HANDOFFS,
};
use crate::session::SessionApi;

/// 会话里存编排器快照的键（Python `COORDINATOR_STATE_KEY`）。
pub const COORDINATOR_STATE_KEY: &str = "__handoff_coordinator__";
/// 会话里存转手历史的键（Python `HANDOFF_HISTORY_KEY`；本模块只定义，M18 用）。
pub const HANDOFF_HISTORY_KEY: &str = "__handoff_history__";

/// 快照里的当前 agent 键（Python 内联字面量 `"current_agent_id"`）。
const STATE_CURRENT_AGENT_KEY: &str = "current_agent_id";
/// 快照里的转手次数键（Python 内联字面量 `"handoff_count"`）。
const STATE_HANDOFF_COUNT_KEY: &str = "handoff_count";

/// 完成单元里的终局（差异 1）。
#[derive(Debug, Clone)]
pub enum HandoffOutcome {
    /// [`HandoffCompletion::complete`] 写入的最终结果。
    Completed(Value),
    /// [`HandoffCompletion::error`] 写入的失败；`BaseError` 不是 `Clone`，
    /// 故以共享句柄交还。
    Failed(Arc<BaseError>),
}

impl HandoffOutcome {
    /// 取结果：成功给 `Value`，失败给错误句柄（Python `Future.result()`
    /// 在失败处抛异常）。
    pub fn result(&self) -> Result<Value, Arc<BaseError>> {
        match self {
            Self::Completed(value) => Ok(value.clone()),
            Self::Failed(error) => Err(Arc::clone(error)),
        }
    }
}

/// Python `asyncio.Future` 的替身：一次写入、多方可等（差异 1）。
///
/// 由 [`HandoffOrchestrator`] 在**构造期**创建（方案 §7 项 12），
/// `HandoffTeam`（M18）`await` 它拿最终结果或失败。
#[derive(Debug)]
pub struct HandoffCompletion {
    slot: watch::Sender<Option<HandoffOutcome>>,
}

impl Default for HandoffCompletion {
    fn default() -> Self {
        Self::new()
    }
}

impl HandoffCompletion {
    /// 建一个尚未完成的完成单元（Python 首次访问 `done_future` 时创建）。
    pub fn new() -> Self {
        let (slot, _receiver) = watch::channel::<Option<HandoffOutcome>>(None);
        Self { slot }
    }

    /// 是否已有终局（Python `done_future.done()`）。
    pub fn is_done(&self) -> bool {
        self.slot.borrow().is_some()
    }

    /// 取终局；尚未写入时 `None`（Python `done_future.result()`，
    /// 但未完成时 Python 会挂住/抛 `InvalidStateError`，Rust 给 `None`）。
    pub fn outcome(&self) -> Option<HandoffOutcome> {
        let slot = self.slot.borrow();
        slot.as_ref().cloned()
    }

    /// 写入最终结果；**首次写入生效**（Python `complete` 的
    /// `if not done_future.done()`）。返回是否本次写入生效。
    pub fn complete(&self, result: Value) -> bool {
        self.store(HandoffOutcome::Completed(result))
    }

    /// 写入失败；**首次写入生效**（Python `error`）。返回是否本次写入生效。
    pub fn error(&self, exception: BaseError) -> bool {
        self.store(HandoffOutcome::Failed(Arc::new(exception)))
    }

    /// 等终局（Python `await done_future`）；已写入则立刻返回。
    pub async fn wait(&self) -> Result<Value, Arc<BaseError>> {
        let mut receiver = self.slot.subscribe();
        loop {
            {
                let slot = receiver.borrow_and_update();
                if let Some(outcome) = slot.as_ref() {
                    return outcome.result();
                }
            }
            // 持 `&self` 期间发送端不可能被 drop（watch 的版本号也让这里
            // 不会漏唤醒）。
            let _ = receiver.changed().await;
        }
    }

    /// 首次写入生效（Python `if not done_future.done()` 的判据）。
    fn store(&self, outcome: HandoffOutcome) -> bool {
        self.slot.send_if_modified(move |slot| {
            if slot.is_some() {
                return false;
            }
            *slot = Some(outcome);
            true
        })
    }
}

/// 编排器的可变状态（Python 的 `_current_agent_id` / `_handoff_count`）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct CoordinatorState {
    current_agent_id: String,
    handoff_count: i64,
}

/// 每会话的转手协调器（Python `HandoffOrchestrator`）。
pub struct HandoffOrchestrator {
    /// Python `_max_handoffs`（`config.max_handoffs`，缺省 10）。
    max_handoffs: i64,
    /// Python `_termination_condition`。
    termination_condition: Option<TerminationCondition>,
    /// Python `_current_agent_id` + `_handoff_count`（差异 4：内部可变）。
    state: Mutex<CoordinatorState>,
    /// Python `_route_graph`。
    route_graph: HashMap<String, HashSet<String>>,
    /// Python `_done_future`（差异 1：构造期创建）。
    completion: HandoffCompletion,
}

impl HandoffOrchestrator {
    /// Python `HandoffOrchestrator(start_agent_id, registered_agents, config=None)`。
    ///
    /// `config` 为 `None` 时用默认值（`max_handoffs = 10`、全网状路由、
    /// 无终止判据）。
    pub fn new(
        start_agent_id: impl Into<String>,
        registered_agents: &[impl AsRef<str>],
        config: Option<&HandoffConfig>,
    ) -> Self {
        let max_handoffs = config.map_or(DEFAULT_MAX_HANDOFFS, |config| config.max_handoffs);
        let termination_condition = config.and_then(|config| config.termination_condition.clone());
        let routes: &[HandoffRoute] = config.map_or(&[], |config| config.routes.as_slice());
        let registered_agent_ids: Vec<String> = registered_agents
            .iter()
            .map(|agent| agent.as_ref().to_string())
            .collect();
        let route_graph = Self::build_route_graph(&registered_agent_ids, routes);
        let start_agent_id = start_agent_id.into();

        log::debug!(
            "[HandoffOrchestrator] created start={start_agent_id:?} max_handoffs={max_handoffs}"
        );

        Self {
            max_handoffs,
            termination_condition,
            state: Mutex::new(CoordinatorState {
                current_agent_id: start_agent_id,
                handoff_count: 0,
            }),
            route_graph,
            completion: HandoffCompletion::new(),
        }
    }

    /// 建允许转手的邻接表（Python `build_route_graph`）。
    ///
    /// `routes` 为空 = 全网状（去掉自环）；非空 = 只认列出的边（`agents`
    /// 之外的源点也会成为键，与 Python 的 `graph.setdefault(r.source, …)` 一致）。
    pub fn build_route_graph(
        agents: &[impl AsRef<str>],
        routes: &[HandoffRoute],
    ) -> HashMap<String, HashSet<String>> {
        let mut graph: HashMap<String, HashSet<String>> = HashMap::new();
        for agent in agents {
            graph.entry(agent.as_ref().to_string()).or_default();
        }
        if routes.is_empty() {
            let agent_ids: Vec<String> = graph.keys().cloned().collect();
            for source in &agent_ids {
                for target in &agent_ids {
                    if source != target {
                        graph
                            .get_mut(source)
                            .expect("source node exists")
                            .insert(target.clone());
                    }
                }
            }
        } else {
            for route in routes {
                graph
                    .entry(route.source.clone())
                    .or_default()
                    .insert(route.target.clone());
            }
        }
        graph
    }

    /// 裁定一次转手（Python `request_handoff`）。
    ///
    /// 返回 `true` = 通过并已更新状态；`false` = 拒绝（次数到顶 / 终止判据命中 /
    /// 路由不允许）。`_reason` 与 Python 同形参——Python 侧从不使用它（差异 8）。
    pub async fn request_handoff(&self, target_id: &str, _reason: Option<&str>) -> bool {
        let (handoff_count, current_agent_id) = self.snapshot();
        if handoff_count >= self.max_handoffs {
            log::debug!("[HandoffOrchestrator] max_handoffs reached, rejecting -> {target_id:?}");
            return false;
        }
        if let Some(condition) = &self.termination_condition {
            // 尽量少持内部锁：判据只拿到 `&self`（差异 4），锁已在上面的
            // `snapshot()` 里放开，这里不跨 `await` 持锁。
            if (condition)(self).await {
                log::debug!(
                    "[HandoffOrchestrator] termination_condition=True, rejecting -> {target_id:?}"
                );
                return false;
            }
        }
        let allowed = self.route_graph.get(&current_agent_id);
        if !allowed.map_or(false, |targets| targets.contains(target_id)) {
            log::warn!(
                "[HandoffOrchestrator] route {current_agent_id:?} -> {target_id:?} not allowed"
            );
            return false;
        }

        let count = {
            let mut state = self.lock_state();
            state.handoff_count += 1;
            state.current_agent_id = target_id.to_string();
            state.handoff_count
        };
        log::debug!("[HandoffOrchestrator] handoff approved -> {target_id:?} count={count}");
        true
    }

    /// 写入最终结果、结束转手链（Python `complete`，差异 3）。
    /// 返回是否本次写入生效（先到先得）。
    pub fn complete(&self, result: Value) -> bool {
        self.completion.complete(result)
    }

    /// 写入失败、把错误抛给 `await` 处（Python `error`，差异 3）。
    /// 返回是否本次写入生效（先到先得）。
    pub fn error(&self, exception: BaseError) -> bool {
        self.completion.error(exception)
    }

    /// 把协调器状态写进会话（Python `save_to_session`）。
    pub fn save_to_session<S: SessionApi + ?Sized>(&self, session: &S) {
        let (handoff_count, current_agent_id) = self.snapshot();
        let mut state: HashMap<String, Value> = HashMap::new();
        state.insert(
            COORDINATOR_STATE_KEY.to_string(),
            json!({
                STATE_CURRENT_AGENT_KEY: current_agent_id,
                STATE_HANDOFF_COUNT_KEY: handoff_count,
            }),
        );
        if let Err(error) = session.update_state(&state) {
            log::warn!(
                "[HandoffOrchestrator] save_to_session failed: {}",
                error.message()
            );
        }
    }

    /// 建协调器并尽量从会话快照续上（Python `restore_from_session`，参序同 Python）。
    ///
    /// 快照缺失/为空 → 从 `start_agent_id` 起步；快照残缺（缺键或类型不符）
    /// → 记 `log::warn!` 并从 `start_agent_id` 起步（差异 6）。
    pub fn restore_from_session<S: SessionApi + ?Sized>(
        session: &S,
        start_agent_id: impl Into<String>,
        registered_agents: &[impl AsRef<str>],
        config: Option<&HandoffConfig>,
    ) -> Self {
        let orchestrator = Self::new(start_agent_id, registered_agents, config);
        let snapshot = match session.get_state(COORDINATOR_STATE_KEY) {
            Some(snapshot) => snapshot,
            None => return orchestrator,
        };
        let snapshot = match snapshot.as_object().filter(|snapshot| !snapshot.is_empty()) {
            Some(snapshot) => snapshot,
            None => return orchestrator,
        };
        match (
            snapshot
                .get(STATE_CURRENT_AGENT_KEY)
                .and_then(Value::as_str),
            snapshot
                .get(STATE_HANDOFF_COUNT_KEY)
                .and_then(Value::as_i64),
        ) {
            (Some(current_agent_id), Some(handoff_count)) => {
                let mut state = orchestrator.lock_state();
                state.current_agent_id = current_agent_id.to_string();
                state.handoff_count = handoff_count;
            }
            _ => log::warn!(
                "[HandoffOrchestrator] coordinator snapshot incomplete, keeping start state"
            ),
        }
        orchestrator
    }

    /// 完成单元（Python `done_future` 属性，差异 1）。
    pub fn completion(&self) -> &HandoffCompletion {
        &self.completion
    }

    /// 本会话已完成的转手次数（Python `handoff_count` 属性）。
    pub fn handoff_count(&self) -> i64 {
        self.lock_state().handoff_count
    }

    /// 下一跳该上场的 agent（Python `current_agent_id` 属性；差异 4：
    /// 从锁里克隆出 `String`）。
    pub fn current_agent_id(&self) -> String {
        self.lock_state().current_agent_id.clone()
    }

    /// 取一份 `(handoff_count, current_agent_id)` 快照（一次性放锁）。
    fn snapshot(&self) -> (i64, String) {
        let state = self.lock_state();
        (state.handoff_count, state.current_agent_id.clone())
    }

    fn lock_state(&self) -> MutexGuard<'_, CoordinatorState> {
        self.state.lock().expect("lock")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{build_error, StatusCode};

    fn agents(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    /// Python `_make_coord`：`agents` 缺省 `["a","b","c"]`、`max_handoffs`
    /// 缺省 10、`routes` / `termination_condition` 缺省 `None`。
    fn make_coord(
        start: &str,
        registered_agents: &[&str],
        routes: Option<Vec<HandoffRoute>>,
        max_handoffs: i64,
        termination_condition: Option<TerminationCondition>,
    ) -> HandoffOrchestrator {
        let mut config = HandoffConfig::new()
            .with_max_handoffs(max_handoffs)
            .with_routes(routes.unwrap_or_default());
        config.termination_condition = termination_condition;
        HandoffOrchestrator::new(start, &agents(registered_agents), Some(&config))
    }

    /// 最常用的一档：`["a","b"]`、`max_handoffs=10`、全网状、无判据。
    fn coord(start: &str, registered_agents: &[&str]) -> HandoffOrchestrator {
        make_coord(start, registered_agents, None, 10, None)
    }

    fn targets(graph: &HashMap<String, HashSet<String>>, agent: &str) -> Vec<String> {
        let mut targets: Vec<String> = graph
            .get(agent)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .collect();
        targets.sort();
        targets
    }

    /// Python `_make_session(MagicMock)`：记 `update_state` 调用、可回放
    /// `get_state`（差异 5：Rust 侧落地为 `SessionApi` 的一个假实现）。
    #[derive(Default)]
    struct FakeSession {
        state: Mutex<HashMap<String, Value>>,
        updates: Mutex<Vec<HashMap<String, Value>>>,
    }

    impl FakeSession {
        fn with_snapshot(snapshot: Value) -> Self {
            let session = Self::default();
            session
                .state
                .lock()
                .expect("lock")
                .insert(COORDINATOR_STATE_KEY.to_string(), snapshot);
            session
        }

        fn update_call_count(&self) -> usize {
            self.updates.lock().expect("lock").len()
        }

        fn last_update(&self) -> HashMap<String, Value> {
            self.updates
                .lock()
                .expect("lock")
                .last()
                .cloned()
                .expect("update_state was called")
        }
    }

    impl SessionApi for FakeSession {
        fn get_session_id(&self) -> &str {
            "fake-session"
        }

        fn get_state(&self, key: &str) -> Option<Value> {
            self.state.lock().expect("lock").get(key).cloned()
        }

        fn update_state(&self, state: &HashMap<String, Value>) -> Result<(), BaseError> {
            self.updates.lock().expect("lock").push(state.clone());
            self.state.lock().expect("lock").extend(state.clone());
            Ok(())
        }
    }

    fn coordinator_snapshot(session: &FakeSession) -> Value {
        session
            .last_update()
            .get(COORDINATOR_STATE_KEY)
            .cloned()
            .expect("coordinator snapshot")
    }

    // ---- 1. build_route_graph（Python `TestBuildRouteGraph`）----

    /// Python `test_full_mesh_no_routes`。Python 另有一条 `test_is_static_method`
    /// （反射断言 `build_route_graph` 是 `staticmethod`）：Rust 无此概念，
    /// 关联函数由调用形态见证（差异 7），与本例同体，故**并 1**。
    #[test]
    fn full_mesh_without_routes() {
        let graph = HandoffOrchestrator::build_route_graph(&["a", "b", "c"], &[]);
        assert_eq!(targets(&graph, "a"), ["b", "c"]);
        assert_eq!(targets(&graph, "b"), ["a", "c"]);
        assert_eq!(targets(&graph, "c"), ["a", "b"]);
    }

    /// Python `test_full_mesh_no_self_loops`.
    #[test]
    fn full_mesh_has_no_self_loops() {
        let graph = HandoffOrchestrator::build_route_graph(&["a", "b"], &[]);
        assert!(!targets(&graph, "a").contains(&"a".to_string()));
        assert!(!targets(&graph, "b").contains(&"b".to_string()));
    }

    /// Python `test_explicit_routes_respected`.
    #[test]
    fn explicit_routes_are_respected() {
        let routes = vec![HandoffRoute::new("a", "b"), HandoffRoute::new("b", "c")];
        let graph = HandoffOrchestrator::build_route_graph(&["a", "b", "c"], &routes);
        assert_eq!(targets(&graph, "a"), ["b"]);
        assert_eq!(targets(&graph, "b"), ["c"]);
        assert_eq!(targets(&graph, "c"), Vec::<String>::new());
    }

    /// Python `test_explicit_routes_non_source_has_empty_set`.
    #[test]
    fn agents_that_never_appear_as_a_source_have_an_empty_target_set() {
        let routes = vec![HandoffRoute::new("a", "b")];
        let graph = HandoffOrchestrator::build_route_graph(&["a", "b", "c"], &routes);
        assert_eq!(graph.get("b"), Some(&HashSet::new()));
        assert_eq!(graph.get("c"), Some(&HashSet::new()));
    }

    /// Python `test_single_agent_empty_targets`.
    #[test]
    fn a_single_agent_has_no_targets() {
        let graph = HandoffOrchestrator::build_route_graph(&["a"], &[]);
        assert_eq!(graph.get("a"), Some(&HashSet::new()));
    }

    /// Python `test_empty_agents_empty_graph`.
    #[test]
    fn no_agents_yield_an_empty_graph() {
        let graph = HandoffOrchestrator::build_route_graph(&[] as &[String], &[]);
        assert!(graph.is_empty());
    }

    /// Python `test_multiple_routes_from_same_source`.
    #[test]
    fn multiple_routes_from_one_source_accumulate() {
        let routes = vec![HandoffRoute::new("a", "b"), HandoffRoute::new("a", "c")];
        let graph = HandoffOrchestrator::build_route_graph(&["a", "b", "c"], &routes);
        assert_eq!(targets(&graph, "a"), ["b", "c"]);
    }

    // ---- 2. 构造（Python `TestHandoffOrchestratorInit`）----

    /// Python `test_initial_handoff_count_zero`.
    #[test]
    fn initial_handoff_count_is_zero() {
        assert_eq!(coord("a", &["a", "b", "c"]).handoff_count(), 0);
    }

    /// Python `test_initial_current_agent_id`.
    #[test]
    fn initial_current_agent_is_the_start_agent() {
        assert_eq!(coord("a", &["a", "b", "c"]).current_agent_id(), "a");
    }

    /// Python `test_no_config_uses_default_max_handoffs`（Python 用 `getattr`
    /// 摸私有字段，Rust 测试在同模块内直接读私有字段）。
    #[test]
    fn no_config_uses_the_default_max_handoffs() {
        let orchestrator = HandoffOrchestrator::new("a", &agents(&["a", "b"]), None);
        assert_eq!(orchestrator.max_handoffs, 10);
    }

    /// Python `test_config_max_handoffs_applied`.
    #[test]
    fn config_max_handoffs_is_applied() {
        assert_eq!(
            make_coord("a", &["a", "b", "c"], None, 3, None).max_handoffs,
            3
        );
    }

    /// Python `test_done_future_initially_none` + `test_done_future_not_done_initially`：
    /// 前者断言"还没创建"、后者断言"尚未完成"；Rust 侧按方案 §7 项 12 改为
    /// **构造期创建**（差异 1），"还没创建"已不存在，两例并成一条
    /// "构造出来就是未完成"。
    #[test]
    fn the_completion_is_pending_from_construction() {
        assert!(!coord("a", &["a", "b", "c"]).completion().is_done());
    }

    // ---- 3. request_handoff（Python `TestRequestHandoff`）----

    /// Python `test_approves_valid_full_mesh_route`.
    #[tokio::test]
    async fn approves_a_valid_full_mesh_route() {
        let orchestrator = coord("a", &["a", "b"]);
        assert!(orchestrator.request_handoff("b", None).await);
    }

    /// Python `test_increments_handoff_count_on_approval`.
    #[tokio::test]
    async fn approval_increments_the_handoff_count() {
        let orchestrator = coord("a", &["a", "b"]);
        orchestrator.request_handoff("b", None).await;
        assert_eq!(orchestrator.handoff_count(), 1);
    }

    /// Python `test_updates_current_agent_id_on_approval`.
    #[tokio::test]
    async fn approval_updates_the_current_agent() {
        let orchestrator = coord("a", &["a", "b"]);
        orchestrator.request_handoff("b", None).await;
        assert_eq!(orchestrator.current_agent_id(), "b");
    }

    /// Python `test_rejects_when_max_handoffs_zero`.
    #[tokio::test]
    async fn rejects_when_max_handoffs_is_zero() {
        let orchestrator = make_coord("a", &["a", "b"], None, 0, None);
        assert!(!orchestrator.request_handoff("b", None).await);
    }

    /// Python `test_rejects_when_max_handoffs_reached`.
    #[tokio::test]
    async fn rejects_when_max_handoffs_is_reached() {
        let orchestrator = make_coord("a", &["a", "b", "c"], None, 1, None);
        assert!(orchestrator.request_handoff("b", None).await);
        assert!(!orchestrator.request_handoff("c", None).await);
    }

    /// Python `test_no_count_increment_on_rejection`.
    #[tokio::test]
    async fn rejection_does_not_increment_the_count() {
        let orchestrator = make_coord("a", &["a", "b"], None, 0, None);
        orchestrator.request_handoff("b", None).await;
        assert_eq!(orchestrator.handoff_count(), 0);
    }

    /// Python `test_no_agent_id_change_on_rejection`.
    #[tokio::test]
    async fn rejection_does_not_change_the_current_agent() {
        let orchestrator = make_coord("a", &["a", "b"], None, 0, None);
        orchestrator.request_handoff("b", None).await;
        assert_eq!(orchestrator.current_agent_id(), "a");
    }

    /// Python `test_rejects_invalid_explicit_route`.
    #[tokio::test]
    async fn rejects_an_explicit_route_that_is_not_allowed() {
        let routes = vec![HandoffRoute::new("a", "b")];
        let orchestrator = make_coord("a", &["a", "b", "c"], Some(routes), 10, None);
        assert!(!orchestrator.request_handoff("c", None).await);
    }

    /// Python `test_approves_valid_explicit_route`.
    #[tokio::test]
    async fn approves_an_explicit_route_that_is_allowed() {
        let routes = vec![HandoffRoute::new("a", "b")];
        let orchestrator = make_coord("a", &["a", "b"], Some(routes), 10, None);
        assert!(orchestrator.request_handoff("b", None).await);
    }

    /// Python `test_rejects_when_sync_termination_true`（差异 2：同步谓词经
    /// `with_sync_termination_condition` 包成统一 async 的判据）。
    #[tokio::test]
    async fn rejects_when_the_sync_termination_condition_is_true() {
        let config = HandoffConfig::new().with_sync_termination_condition(|_orchestrator| true);
        let orchestrator = HandoffOrchestrator::new("a", &agents(&["a", "b"]), Some(&config));
        assert!(!orchestrator.request_handoff("b", None).await);
    }

    /// Python `test_approves_when_sync_termination_false`.
    #[tokio::test]
    async fn approves_when_the_sync_termination_condition_is_false() {
        let config = HandoffConfig::new().with_sync_termination_condition(|_orchestrator| false);
        let orchestrator = HandoffOrchestrator::new("a", &agents(&["a", "b"]), Some(&config));
        assert!(orchestrator.request_handoff("b", None).await);
    }

    /// Python `test_rejects_when_async_termination_true`.
    #[tokio::test]
    async fn rejects_when_the_async_termination_condition_is_true() {
        let condition: TerminationCondition = Arc::new(|_orchestrator| Box::pin(async { true }));
        let orchestrator = make_coord("a", &["a", "b"], None, 10, Some(condition));
        assert!(!orchestrator.request_handoff("b", None).await);
    }

    /// Python `test_approves_when_async_termination_false`.
    #[tokio::test]
    async fn approves_when_the_async_termination_condition_is_false() {
        let condition: TerminationCondition = Arc::new(|_orchestrator| Box::pin(async { false }));
        let orchestrator = make_coord("a", &["a", "b"], None, 10, Some(condition));
        assert!(orchestrator.request_handoff("b", None).await);
    }

    /// Python `test_chained_handoffs_track_count`.
    #[tokio::test]
    async fn chained_handoffs_track_the_count() {
        let orchestrator = make_coord("a", &["a", "b", "c"], None, 5, None);
        orchestrator.request_handoff("b", None).await;
        orchestrator.request_handoff("c", None).await;
        assert_eq!(orchestrator.handoff_count(), 2);
    }

    /// Python `test_chained_handoffs_track_current_agent`.
    #[tokio::test]
    async fn chained_handoffs_track_the_current_agent() {
        let orchestrator = make_coord("a", &["a", "b", "c"], None, 5, None);
        orchestrator.request_handoff("b", None).await;
        orchestrator.request_handoff("c", None).await;
        assert_eq!(orchestrator.current_agent_id(), "c");
    }

    // ---- 4. complete / error（Python `TestCompleteAndError`，差异 3：同步）----

    /// Python `test_complete_resolves_future`.
    #[test]
    fn complete_resolves_the_completion() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        assert!(orchestrator.complete(json!({ "answer": 42 })));
        let resolved = orchestrator
            .completion()
            .outcome()
            .expect("outcome")
            .result()
            .expect("completed");
        assert_eq!(resolved, json!({ "answer": 42 }));
    }

    /// Python `test_complete_with_none_result`（Python `None` → `Value::Null`）。
    #[test]
    fn complete_accepts_a_null_result() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        orchestrator.complete(Value::Null);
        let resolved = orchestrator
            .completion()
            .outcome()
            .expect("outcome")
            .result()
            .expect("completed");
        assert_eq!(resolved, Value::Null);
    }

    /// Python `test_complete_idempotent_first_wins`.
    #[test]
    fn complete_is_first_wins() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        assert!(orchestrator.complete(json!("first")));
        assert!(!orchestrator.complete(json!("second")));
        let resolved = orchestrator
            .completion()
            .outcome()
            .expect("outcome")
            .result()
            .expect("completed");
        assert_eq!(resolved, json!("first"));
    }

    /// Python `test_error_rejects_future`（Python 断言 `.result()` 抛
    /// `ValueError("boom")`；Rust 给 `Err(Arc<BaseError>)`，见差异 1）。
    #[test]
    fn error_fails_the_completion() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        assert!(orchestrator.error(build_error(StatusCode::AgentGroupExecutionError, "boom")));
        let error = orchestrator
            .completion()
            .outcome()
            .expect("outcome")
            .result()
            .expect_err("failure");
        assert!(error.message().contains("boom"));
    }

    /// Python `test_error_idempotent_first_exception_wins`.
    #[test]
    fn error_is_first_wins() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        assert!(orchestrator.error(build_error(StatusCode::AgentGroupExecutionError, "first")));
        assert!(!orchestrator.error(build_error(StatusCode::AgentGroupExecutionError, "second")));
        let error = orchestrator
            .completion()
            .outcome()
            .expect("outcome")
            .result()
            .expect_err("failure");
        assert!(error.message().contains("first"));
    }

    /// Python `test_done_future_done_after_complete`.
    #[test]
    fn the_completion_is_done_after_complete() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        orchestrator.complete(json!("ok"));
        assert!(orchestrator.completion().is_done());
    }

    /// Python `test_done_future_done_after_error`.
    #[test]
    fn the_completion_is_done_after_error() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        orchestrator.error(build_error(StatusCode::AgentGroupExecutionError, "err"));
        assert!(orchestrator.completion().is_done());
    }

    // ---- 5. 完成单元（Python `TestDoneFuture` + 1 条原生）----

    /// Python `test_done_future_is_asyncio_future`：`isinstance(…, asyncio.Future)`
    /// 是运行期类型查；Rust 侧改写为**行为见证**——完成单元可真被 `await`
    /// 到终局（M18 就靠它）。
    #[tokio::test]
    async fn the_completion_is_awaitable() {
        let orchestrator = Arc::new(coord("a", &["a", "b", "c"]));
        let waiter = {
            let orchestrator = Arc::clone(&orchestrator);
            tokio::spawn(async move { orchestrator.completion().wait().await })
        };
        orchestrator.complete(json!({ "answer": 42 }));
        assert_eq!(
            waiter.await.expect("join").expect("result"),
            json!({ "answer": 42 })
        );
    }

    /// Python `test_done_future_cached`（`done_future is done_future`）：
    /// Rust 侧访问器返回同一个完成单元的引用。
    #[test]
    fn the_completion_is_the_same_cell() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        assert!(std::ptr::eq(
            orchestrator.completion(),
            orchestrator.completion()
        ));
    }

    /// Rust 原生：`wait()` 把失败原样交回（Python 侧对应的
    /// `await done_future` 抛异常）。
    #[tokio::test]
    async fn wait_reports_the_failure() {
        let orchestrator = coord("a", &["a", "b", "c"]);
        orchestrator.error(build_error(StatusCode::AgentGroupExecutionError, "boom"));
        let error = orchestrator.completion().wait().await.expect_err("wait");
        assert!(error.message().contains("boom"));
    }

    // ---- 6. 属性（Python `TestProperties`）----

    /// Python `test_handoff_count_zero_initially`.
    #[test]
    fn handoff_count_is_zero_initially() {
        assert_eq!(coord("a", &["a", "b", "c"]).handoff_count(), 0);
    }

    /// Python `test_current_agent_id_reflects_start`.
    #[test]
    fn current_agent_reflects_the_start_agent() {
        assert_eq!(coord("x", &["x", "y"]).current_agent_id(), "x");
    }

    /// Python `test_handoff_count_increments`.
    #[tokio::test]
    async fn handoff_count_increments() {
        let orchestrator = coord("a", &["a", "b"]);
        orchestrator.request_handoff("b", None).await;
        assert_eq!(orchestrator.handoff_count(), 1);
    }

    /// Python `test_current_agent_id_updates`.
    #[tokio::test]
    async fn current_agent_updates() {
        let orchestrator = coord("a", &["a", "b"]);
        orchestrator.request_handoff("b", None).await;
        assert_eq!(orchestrator.current_agent_id(), "b");
    }

    // ---- 7. 存档 / 续跑（Python `TestSaveRestoreSession`）----

    /// Python `test_save_calls_update_state`.
    #[tokio::test]
    async fn save_calls_update_state_once() {
        let orchestrator = coord("a", &["a", "b"]);
        orchestrator.request_handoff("b", None).await;
        let session = FakeSession::default();
        orchestrator.save_to_session(&session);
        assert_eq!(session.update_call_count(), 1);
    }

    /// Python `test_save_persists_current_agent`.
    #[tokio::test]
    async fn save_persists_the_current_agent() {
        let orchestrator = coord("a", &["a", "b"]);
        orchestrator.request_handoff("b", None).await;
        let session = FakeSession::default();
        orchestrator.save_to_session(&session);
        assert_eq!(coordinator_snapshot(&session)[STATE_CURRENT_AGENT_KEY], "b");
    }

    /// Python `test_save_persists_handoff_count`.
    #[tokio::test]
    async fn save_persists_the_handoff_count() {
        let orchestrator = coord("a", &["a", "b"]);
        orchestrator.request_handoff("b", None).await;
        let session = FakeSession::default();
        orchestrator.save_to_session(&session);
        assert_eq!(coordinator_snapshot(&session)[STATE_HANDOFF_COUNT_KEY], 1);
    }

    /// Python `test_restore_with_snapshot`.
    #[test]
    fn restore_with_a_snapshot_restores_agent_and_count() {
        let session = FakeSession::with_snapshot(json!({
            STATE_CURRENT_AGENT_KEY: "b",
            STATE_HANDOFF_COUNT_KEY: 3,
        }));
        let orchestrator =
            HandoffOrchestrator::restore_from_session(&session, "a", &agents(&["a", "b"]), None);
        assert_eq!(orchestrator.current_agent_id(), "b");
        assert_eq!(orchestrator.handoff_count(), 3);
    }

    /// Python `test_restore_without_snapshot_uses_start` + `test_restore_is_classmethod`
    /// + `test_restore_returns_orchestrator_instance`：后两条是"类方法"与
    /// `isinstance` 的运行期反射断言，Rust 侧由**关联函数调用形态**与**静态返回
    /// 类型**见证（差异 7），与本例同体，故**并 1**。
    #[test]
    fn restore_without_a_snapshot_starts_from_the_start_agent() {
        let session = FakeSession::default();
        let orchestrator =
            HandoffOrchestrator::restore_from_session(&session, "a", &agents(&["a", "b"]), None);
        assert_eq!(orchestrator.current_agent_id(), "a");
        assert_eq!(orchestrator.handoff_count(), 0);
    }

    /// Python `test_save_restore_round_trip`。
    #[tokio::test]
    async fn save_restore_round_trip() {
        let orchestrator = make_coord("a", &["a", "b", "c"], None, 5, None);
        orchestrator.request_handoff("b", None).await;
        orchestrator.request_handoff("c", None).await;

        let session = FakeSession::default();
        orchestrator.save_to_session(&session);

        let restored = HandoffOrchestrator::restore_from_session(
            &session,
            "a",
            &agents(&["a", "b", "c"]),
            None,
        );
        assert_eq!(restored.current_agent_id(), "c");
        assert_eq!(restored.handoff_count(), 2);
    }
}
