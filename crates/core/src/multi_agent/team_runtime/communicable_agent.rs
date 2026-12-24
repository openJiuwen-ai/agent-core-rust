//! `CommunicableAgent` — 混入式通信能力（M13）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.team_runtime.communicable_agent`
//! （`communicable_agent.py`，165 行）：一个把"P2P 发送 / 主题发布 / 订阅"三件事
//! 挂到 agent 身上的 mixin。Python 的用法是多重继承
//! （`class MyAgent(CommunicableAgent, BaseAgent)`），Rust 无继承，故本移植把它
//! 落成**一个持有绑定状态的普通结构体**，由需要通信能力的 agent 以字段内嵌
//! （M18 的 `ContainerAgent`、M20 的 `SupervisorAgent` 都这么做）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `CommunicableAgent.__init__` | [`CommunicableAgent::new`] | 状态即字段 |
//! | `bind_runtime(runtime, agent_id)` | 同名方法 | 见差异 1、2 |
//! | `is_bound` / `runtime` / `agent_id` 属性 | 同名方法 | 属性 → 方法 |
//! | `send` / `publish` / `subscribe` / `unsubscribe` | 同名方法 | 全部转发运行时 |
//!
//! # 与 Python 的差异
//!
//! 1. **绑定的是 `Weak<TeamRuntime>`，不是强引用**。Python 的 `self._runtime`
//!    持强引用；绑定的源头是 [`TeamRuntime::register_agent`] 的 provider 包装器，
//!    而包装器活在本进程的**全局 agent 注册表**里——强引用会让每个建过 agent 的
//!    运行时永不析构。故此处存 `Weak`，用时升级；升级失败（运行时已析构）与
//!    "从未绑定"走同一条错误文案（Python 里后者才会发生）。
//! 2. **身份判断按地址**：Python 的幂等判断是 `self._runtime is runtime`，Rust 用
//!    `Weak::ptr_eq` 比较同一分配。
//! 3. **日志前缀固定 `[CommunicableAgent]`**：Python 记的是
//!    `self.__class__.__name__`（具体 agent 类名，如 `ContainerAgent`），Rust 的
//!    混入是共享结构体，拿不到宿主类型名。
//! 4. **无 `__init__` 的协作式 `*args, **kwargs`**：Python 的 mixin 构造器把
//!    参数透传给 `super()`；Rust 结构体只初始化自己的两个字段。
//!
//! 层位：第 4 层（随 `multi_agent`）；只依赖同层的 [`TeamRuntime`] 与
//! `common::exception`，不命名 `crate::runner` / `crate::duplexagent`。

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use serde_json::Value;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::multi_agent::team_runtime::team_runtime::{P2pSendFailure, TeamRuntime};

/// 未绑定运行时时的错误文案（Python `communicable_agent.py:89-90` 与
/// `:100-101` 两处同文案，`runtime` / `agent_id` 两个属性共用）。
const NOT_BOUND_MESSAGE: &str =
    "Agent not bound to a TeamRuntime. Register the agent with a TeamRuntime first.";

/// 给 agent 加通信能力的混入（Python `CommunicableAgent`）。
///
/// 绑定由 [`TeamRuntime::register_agent`] 的 provider 包装器在 agent 首次创建时
/// 自动完成（Python `_wrap_provider` 的 `isinstance(agent, CommunicableAgent)`
/// 分支）；若要手工绑定，调用 [`CommunicableAgent::bind_runtime`]。
///
/// ```
/// use openjiuwen_core::multi_agent::team_runtime::CommunicableAgent;
/// let comm = CommunicableAgent::new();
/// assert!(!comm.is_bound());
/// ```
/// `Clone` 是 M20 的缝：[`P2PAbilityManager`] 持一份混入**快照**（Python 直接
/// 把宿主 `self` 交出去，Rust 造不出那种形状），宿主在每次 `invoke` / `stream`
/// 入口刷新它。两个字段都是可克隆的（`Weak` 的克隆仍指向同一分配）。
///
/// [`P2PAbilityManager`]: crate::multi_agent::teams::hierarchical_msgbus::P2PAbilityManager
#[derive(Debug, Default, Clone)]
pub struct CommunicableAgent {
    /// 绑定的运行时（弱引用，见差异 1）。
    runtime: Option<Weak<TeamRuntime>>,
    /// 本 agent 在运行时里的 id。
    agent_id: Option<String>,
}

impl CommunicableAgent {
    /// 未绑定的新实例（Python `CommunicableAgent()` 的两个 `None` 字段）。
    pub fn new() -> Self {
        Self::default()
    }

    /// 绑定运行时与本 agent 的 id（Python `bind_runtime`）。
    ///
    /// 幂等：同一运行时 + 同一 id 再绑一次直接返回；换运行时或换 id 则**告警**
    /// 后覆盖（Python 行为一致）。
    pub fn bind_runtime(&mut self, runtime: &Arc<TeamRuntime>, agent_id: &str) {
        if self.is_bound() {
            if self.bound_to(runtime, agent_id) {
                return;
            }
            let previous = self.agent_id.clone().unwrap_or_default();
            log::warn!(
                "[CommunicableAgent] Agent '{previous}' is already bound to a runtime. \
                 Rebinding may cause unexpected behavior."
            );
        }
        self.runtime = Some(Arc::downgrade(runtime));
        self.agent_id = Some(agent_id.to_string());
    }

    /// 是否已绑定（Python `is_bound`）：运行时与 id 都在才算绑定。
    pub fn is_bound(&self) -> bool {
        self.runtime.is_some() && self.agent_id.is_some()
    }

    /// 绑定的运行时（Python `runtime` 属性）；未绑定或运行时已析构则报错。
    pub fn runtime(&self) -> Result<Arc<TeamRuntime>, BaseError> {
        self.runtime
            .as_ref()
            .and_then(Weak::upgrade)
            .ok_or_else(not_bound_error)
    }

    /// 本 agent 的 id（Python `agent_id` 属性）；未绑定则报错。
    pub fn agent_id(&self) -> Result<&str, BaseError> {
        self.agent_id.as_deref().ok_or_else(not_bound_error)
    }

    /// 给另一个 agent 发 P2P 消息并等回应（Python `send`）。
    ///
    /// 发送方就是自己的 `agent_id`——调用点无法伪造。
    pub async fn send(
        &self,
        message: Value,
        recipient: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
    ) -> Result<Value, BaseError> {
        self.send_with_metadata(message, recipient, session_id, timeout, HashMap::new())
            .await
    }

    /// [`Self::send`] carrying P2P task-correlation metadata (P3.4). The
    /// runtime puts the map on the envelope; the router copies it onto the
    /// worker session.
    pub async fn send_with_metadata(
        &self,
        message: Value,
        recipient: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
        metadata: HashMap<String, Value>,
    ) -> Result<Value, BaseError> {
        self.send_with_metadata_detailed(message, recipient, session_id, timeout, metadata)
            .await
            .map_err(|failure| failure.error)
    }

    /// 绑定失败时尚未进入运行时，其他失败的派发状态由实际发送方提供。
    pub(in crate::multi_agent) async fn send_with_metadata_detailed(
        &self,
        message: Value,
        recipient: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
        metadata: HashMap<String, Value>,
    ) -> Result<Value, P2pSendFailure> {
        let runtime = self.runtime().map_err(P2pSendFailure::rejected)?;
        let agent_id = self.agent_id().map_err(P2pSendFailure::rejected)?;
        runtime
            .send_with_metadata_detailed(
                message, recipient, agent_id, session_id, timeout, metadata,
            )
            .await
    }

    /// 把消息发布到主题（Python `publish`）。
    pub async fn publish(
        &self,
        message: Value,
        topic_id: &str,
        session_id: Option<&str>,
    ) -> Result<(), BaseError> {
        let runtime = self.runtime()?;
        let agent_id = self.agent_id()?.to_string();
        runtime
            .publish(message, topic_id, &agent_id, session_id)
            .await
    }

    /// 订阅主题模式（Python `subscribe`）。
    pub async fn subscribe(&self, topic: &str) -> Result<(), BaseError> {
        let runtime = self.runtime()?;
        let agent_id = self.agent_id()?.to_string();
        runtime.subscribe(&agent_id, topic).await
    }

    /// 退订主题模式（Python `unsubscribe`）。
    pub async fn unsubscribe(&self, topic: &str) -> Result<(), BaseError> {
        let runtime = self.runtime()?;
        let agent_id = self.agent_id()?.to_string();
        runtime.unsubscribe(&agent_id, topic).await
    }

    /// Python 的 `self._runtime is runtime and self._agent_id == agent_id`。
    fn bound_to(&self, runtime: &Arc<TeamRuntime>, agent_id: &str) -> bool {
        match self.runtime.as_ref() {
            Some(stored) => {
                stored.ptr_eq(&Arc::downgrade(runtime))
                    && self.agent_id.as_deref() == Some(agent_id)
            }
            None => false,
        }
    }
}

/// Python `build_error(StatusCode.AGENT_TEAM_EXECUTION_ERROR, error_msg=…)`。
fn not_bound_error() -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupExecutionError,
        "",
        &[("error_msg", Value::from(NOT_BOUND_MESSAGE))],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    use crate::multi_agent_bridge::TeamAgentExecutor;
    use crate::runner::ResourceMgr;
    use crate::session::session::Session;
    use crate::agent_base::agent_card::AgentCard;
    use tokio::sync::RwLock;

    /// Stand-in for `Runner.run_agent`: records the sender/target it was asked
    /// to run and answers `"{agent_id}-response"`（与 M12 用例同款桩，团队用例
    /// 各自持有小桩，避免用例之间共享可变的进程状态）。
    #[derive(Default)]
    struct StubExecutor {
        seen: StdMutex<Vec<String>>,
    }

    #[async_trait::async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            _inputs: Value,
            _session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.seen.lock().expect("lock").push(agent_id.to_string());
            Ok(Value::from(format!("{agent_id}-response")))
        }
    }

    fn runtime_with(executor: Arc<StubExecutor>) -> Arc<TeamRuntime> {
        TeamRuntime::new_with_ports(None, Some(executor), None)
    }

    /// 注册一个 agent（走本地注册表，避开进程全局的 A 类槽）。
    async fn register(runtime: &Arc<TeamRuntime>, agent_id: &str) {
        runtime
            .register_agent_with(
                AgentCard::new(agent_id, agent_id, "test agent"),
                Arc::new(|| panic!("provider must not be called")),
                Some(Arc::new(RwLock::new(ResourceMgr::new()))),
            )
            .await
            .expect("registration succeeds");
        assert!(runtime.has_agent(agent_id));
    }

    /// Python 绑定在 M12 包装器里自动完成；这里手工绑一份用于验证绑定语义。
    fn bound_comm(runtime: &Arc<TeamRuntime>, agent_id: &str) -> CommunicableAgent {
        let mut comm = CommunicableAgent::new();
        comm.bind_runtime(runtime, agent_id);
        comm
    }

    /// Python `test_is_bound_false_before_binding`.
    #[test]
    fn is_bound_is_false_before_binding() {
        assert!(!CommunicableAgent::new().is_bound());
    }

    /// Python `test_is_bound_true_after_bind_runtime`.
    #[test]
    fn is_bound_is_true_after_binding() {
        let runtime = runtime_with(Arc::new(StubExecutor::default()));
        assert!(bound_comm(&runtime, "agent_a").is_bound());
    }

    /// Python `test_runtime_property_returns_bound_runtime`：Python 是
    /// `agent.runtime is runtime`，Rust 按 `Arc` 地址判同一分配。
    #[test]
    fn runtime_accessor_returns_the_bound_runtime() {
        let runtime = runtime_with(Arc::new(StubExecutor::default()));
        let comm = bound_comm(&runtime, "agent_a");
        assert!(Arc::ptr_eq(&comm.runtime().expect("bound"), &runtime));
    }

    /// Python `test_agent_id_property_returns_bound_id`.
    #[test]
    fn agent_id_accessor_returns_the_bound_id() {
        let runtime = runtime_with(Arc::new(StubExecutor::default()));
        assert_eq!(
            bound_comm(&runtime, "agent_a").agent_id().unwrap(),
            "agent_a"
        );
    }

    /// Python `test_runtime_property_raises_when_not_bound`.
    #[test]
    fn runtime_accessor_errors_when_not_bound() {
        // `TeamRuntime` 不实现 `Debug`，故取 `err()` 而不是 `expect_err`。
        let error = CommunicableAgent::new().runtime().err().expect("unbound");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error.message().contains("Agent not bound to a TeamRuntime"),
            "{}",
            error.message()
        );
    }

    /// Python `test_agent_id_property_raises_when_not_bound`.
    #[test]
    fn agent_id_accessor_errors_when_not_bound() {
        let error = CommunicableAgent::new().agent_id().expect_err("unbound");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error
                .message()
                .contains("Register the agent with a TeamRuntime first."),
            "{}",
            error.message()
        );
    }

    /// Python `test_bind_runtime_idempotent_same_runtime_same_id`：同一对值再绑
    /// 一次不改变状态（Python 用 caplog 断言没告警，Rust 侧只看状态）。
    #[test]
    fn binding_the_same_runtime_and_id_twice_is_idempotent() {
        let runtime = runtime_with(Arc::new(StubExecutor::default()));
        let mut comm = bound_comm(&runtime, "agent_a");
        comm.bind_runtime(&runtime, "agent_a");
        assert!(comm.is_bound());
        assert_eq!(comm.agent_id().unwrap(), "agent_a");
        assert!(Arc::ptr_eq(&comm.runtime().unwrap(), &runtime));
    }

    /// Python `test_bind_runtime_rebind_different_runtime_warns`：告警之外，
    /// **新值生效**（Python 另有 caplog 断言，Rust 无日志捕获等价物，见差异 3）。
    #[test]
    fn rebinding_a_different_runtime_takes_the_new_values() {
        let first = runtime_with(Arc::new(StubExecutor::default()));
        let second = runtime_with(Arc::new(StubExecutor::default()));
        let mut comm = bound_comm(&first, "agent_a");
        comm.bind_runtime(&second, "agent_b");
        assert_eq!(comm.agent_id().unwrap(), "agent_b");
        assert!(Arc::ptr_eq(&comm.runtime().unwrap(), &second));
    }

    /// Rust 原生：`send` 以自身 id 为 sender 打到运行时的 P2P 通道（Python
    /// 用例只做签名反射，见 M13 方案 §3.2）。
    #[tokio::test]
    async fn send_delegates_to_the_bound_runtime() {
        let executor = Arc::new(StubExecutor::default());
        let runtime = runtime_with(executor.clone());
        register(&runtime, "recipient").await;
        let comm = bound_comm(&runtime, "sender");

        let response = comm
            .send(Value::from("ping"), "recipient", None, None)
            .await
            .expect("send succeeds");
        assert_eq!(response, Value::from("recipient-response"));
        assert_eq!(
            executor.seen.lock().expect("lock").as_slice(),
            ["recipient".to_string()]
        );
        runtime.stop().await;
    }

    /// Rust 原生：`publish` 用自身 id 发布，订阅者（这里就是自己）收到。
    #[tokio::test]
    async fn publish_subscribe_and_unsubscribe_delegate_to_the_bound_runtime() {
        let executor = Arc::new(StubExecutor::default());
        let runtime = runtime_with(executor.clone());
        register(&runtime, "worker").await;
        let comm = bound_comm(&runtime, "worker");

        comm.subscribe("events").await.expect("subscribe");
        comm.publish(Value::from("evt"), "events", None)
            .await
            .expect("publish");
        for _ in 0..200 {
            if !executor.seen.lock().expect("lock").is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            executor.seen.lock().expect("lock").as_slice(),
            ["worker".to_string()]
        );

        comm.unsubscribe("events").await.expect("unsubscribe");
        assert_eq!(runtime.get_subscription_count(), 0);
        runtime.stop().await;
    }

    /// Rust 原生（差异 1）：运行时析构后，弱引用升级失败 → 与"从未绑定"同文案。
    #[tokio::test]
    async fn send_errors_once_the_bound_runtime_is_dropped() {
        let comm = {
            let runtime = runtime_with(Arc::new(StubExecutor::default()));
            bound_comm(&runtime, "sender")
        };
        assert!(comm.is_bound(), "绑定状态仍在（Python 语义）");
        let error = comm
            .send(Value::from("ping"), "recipient", None, None)
            .await
            .expect_err("runtime dropped");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error.message().contains("Agent not bound to a TeamRuntime"),
            "{}",
            error.message()
        );
    }
}
