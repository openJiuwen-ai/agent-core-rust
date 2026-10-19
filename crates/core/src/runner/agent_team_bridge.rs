//! [`crate::multi_agent_bridge`]（端口族 B 类）的 runner 侧实现与安装。
//!
//! 端口文件不命名 `crate::runner`，所以「用 `Runner::run_agent` / 用
//! `CallbackFramework` 背靠这两个 trait」这件事落在本文件——
//! runner → 端口方向合法（同 `runner/resource.rs` 里的 A 类三个 `impl`）。
//!
//! 安装时机：`Runner::global()` 的 `get_or_init`，与 A 类端口的
//! `global_resource_registry::init` 同处（方案 §3.2：「`Runner::global()`
//! 初始化处一并安装」）。`OnceLock` 幂等，重复调用被忽略。

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::multi_agent_bridge::{TeamAgentExecutor, TeamEvent, TeamEventPayload, TeamEvents};
use crate::session::session::Session;

use super::runner::{AgentRef, Runner};

/// 用 `Runner::run_agent` 背靠 [`TeamAgentExecutor`]。
struct RunnerTeamAgentExecutor;

#[async_trait]
impl TeamAgentExecutor for RunnerTeamAgentExecutor {
    async fn run_agent(
        &self,
        agent_id: &str,
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        // `Runner::run_agent` 返回 `Arc<dyn RResult<Value>>`；这里归一化成朴素
        // `Result` 交给 multi_agent（本批不把 `Ok`/`Error` 结构体惯用法外溢）。
        // 拆解写法同 `runner/server_adapter/agent_adapter.rs::AgentHandlers::invoke`。
        let outcome = Runner::run_agent(AgentRef::Id(agent_id.to_string()), inputs, session).await;
        if outcome.is_ok() {
            match outcome.get_value() {
                Some(v) => Ok(v.clone()),
                // 形状破损的兜底（`run_agent` 不会产出这种结果）。错误码沿用
                // 本调用点统一的 `RunnerRunAgentError`——它正是 Python
                // `message_router` 在 `Runner.run_agent` 任何失败上抛的码。
                None => Err(build_error(
                    StatusCode::RunnerRunAgentError,
                    format!("agent_id={agent_id}, reason=run_agent ok result had no value"),
                )),
            }
        } else {
            match outcome.get_error() {
                // `BaseError` 不可 Clone，按 `status` + `message` 重建
                // （沿用 agent_adapter 的做法；错误链本层不消费）。
                Some(e) => Err(build_error(e.status(), e.message())),
                None => Err(build_error(
                    StatusCode::RunnerRunAgentError,
                    format!("agent_id={agent_id}, reason=run_agent error result had no error"),
                )),
            }
        }
    }
}

/// 用进程级 `CallbackFramework` 背靠 [`TeamEvents`]。
struct RunnerTeamEvents;

#[async_trait]
impl TeamEvents for RunnerTeamEvents {
    async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
        // Python 是 `trigger(event, **kwargs)`；Rust 的对应口是
        // `trigger_kwargs(event, HashMap)`。返回值（各 handler 的结果列表）
        // 与 Python 一样丢弃，handler 异常由框架吞掉并记日志。
        let kwargs: HashMap<String, Value> = payload.into_iter().collect();
        Runner::callback_framework()
            .trigger_kwargs(event.as_str(), kwargs)
            .await;
    }
}

/// Install the B-class bridge (idempotent). Called from `Runner::global()`.
pub(crate) fn install() {
    crate::multi_agent_bridge::install(
        Arc::new(RunnerTeamAgentExecutor),
        Arc::new(RunnerTeamEvents),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::pin::Pin;
    use std::sync::Mutex;

    use futures::Stream;

    use crate::runner::callback::types::Callback;
    use crate::session::stream::OutputSchema;
    use crate::single_agent::ability::BaseAbilityManager;
    use crate::single_agent::agent_card::AgentCard;
    use crate::single_agent::base::{AgentFactory, BaseAgent};
    use crate::single_agent::prompt_builder::SystemPromptBuilder;
    use crate::single_agent::rail::AgentRail;

    /// 最小 `BaseAgent`（同 `global_resource_registry.rs` / `runner/resource.rs`
    /// 用例里的同款夹具——三处各留一份，保持用例自足）。
    struct DummyAgent {
        card: AgentCard,
        ability: BaseAbilityManager,
        prompt: SystemPromptBuilder,
    }

    impl DummyAgent {
        fn new(id: &str) -> Self {
            Self {
                card: AgentCard::new(id, id, "dummy"),
                ability: BaseAbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
            }
        }
    }

    #[async_trait]
    impl BaseAgent for DummyAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
            &mut self.ability
        }
        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt
        }
        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt
        }
        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }
        async fn invoke(
            &mut self,
            _inputs: Value,
            _session: Option<Session>,
        ) -> Result<Value, BaseError> {
            Ok(serde_json::json!({"dummy": true}))
        }
        fn stream(
            self: Box<Self>,
            _inputs: Value,
            _session: Option<Session>,
        ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            drop(self);
            Box::pin(futures::stream::empty())
        }
    }

    /// 端口装上后两个槽都指向 runner 侧实现。
    #[tokio::test]
    async fn runner_global_installs_the_bridge() {
        let _ = Runner::global(); // 幂等安装；本进程首个调用者负责装
        assert!(crate::multi_agent_bridge::executor().is_some());
        assert!(crate::multi_agent_bridge::events().is_some());
    }

    /// 未注册的 agent 报错不 panic，且错误码是 `RunnerRunAgentError` ——
    /// Python `message_router` 对该调用的**任何**失败都抛这个码
    /// （`message_router.py:71-76` / `:155-160`）。
    #[tokio::test]
    async fn unregistered_agent_is_a_run_agent_error() {
        let executor = crate::multi_agent_bridge::executor().expect("bridge installed");
        let err = executor
            .run_agent("m03-not-registered", Value::Null, None)
            .await
            .expect_err("unknown agent must fail");
        assert_eq!(err.status(), StatusCode::RunnerRunAgentError);
    }

    /// 已注册的 agent 经端口跑通，返回朴素 `Value`（`RResult` 已归一化）。
    #[tokio::test]
    async fn registered_agent_returns_a_plain_value() {
        let factory: AgentFactory =
            Arc::new(|| Box::new(DummyAgent::new("m03-ok")) as Box<dyn BaseAgent>);
        Runner::global().write().await.add_agent(
            AgentCard::new("m03-ok", "M03 Ok", "d"),
            factory,
            "",
        );

        let executor = crate::multi_agent_bridge::executor().expect("bridge installed");
        let out = executor
            .run_agent("m03-ok", serde_json::json!({"ping": 1}), None)
            .await
            .expect("registered agent runs");
        assert_eq!(out["dummy"], serde_json::json!(true));
    }

    /// 事件端把 (事件, 载荷) 转成 `trigger_kwargs` —— 用假 handler 收口。
    /// 事件名是 team 专有的，不触引擎/agent 的控制流事件
    /// （同 `graph::hooks` 用例的顾虑）。
    #[tokio::test]
    async fn team_events_reach_the_callback_framework() {
        let _ = Runner::global();
        let seen = Arc::new(Mutex::new(Vec::<HashMap<String, Value>>::new()));
        let captured = Arc::clone(&seen);
        let cb: Callback = Arc::new(move |kwargs: HashMap<String, Value>| {
            captured.lock().expect("lock").push(kwargs);
            Value::Null
        });
        let fw = Runner::callback_framework();
        let event = crate::multi_agent_bridge::events::AGENT_P2P_RECEIVED;
        // 用独立 namespace 注册，收尾按 namespace 注销——`unregister(event, key)`
        // 要的是 `id_key()`（`name@created_at`），按名字注销匹配不上；而
        // "default" namespace 是全进程共用的，不能整体清。
        const NS: &str = "m03-bridge-probe";
        fw.register(
            event,
            cb,
            0,
            false,
            NS,
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            NS,
            "sync",
        )
        .await;

        let events = crate::multi_agent_bridge::events().expect("bridge installed");
        let mut payload = TeamEventPayload::new();
        payload.insert(
            "recipient".to_string(),
            Value::String("m03-target".to_string()),
        );
        events.emit(TeamEvent::P2pReceived, payload).await;

        // 注销本用例的探针，别把回调留给后续用例（进程级框架）。
        fw.unregister_namespace(NS).await;
        let got = seen.lock().expect("lock");
        assert_eq!(got.len(), 1, "probe handler must have been triggered once");
        assert_eq!(got[0]["recipient"], Value::String("m03-target".into()));
    }
}
