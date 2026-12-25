// Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.

//! ReAct controller agent with Matcher routing + [`ReactLoop`] task execution.
//!
//! Faithful port of java `duplexagent/DuplexReActAgent.java` (316 lines).
//! Owns a [`DuplexController`] + [`ReactLoop`] + [`DuplexAbilityManager`] and
//! is the host agent (`DuplexHostAgent`) the sunk scheduler/react/async
//! subsystems bind to. This is the keystone consumer that makes
//! [`DuplexAbilityManager`] (B-2) + [`ReactLoop`] + [`DuplexController`] live.
//!
//! # Cycle break (self-referential host back-ref)
//! Java wires `this` as the host into `ReActTaskExecutor` + `RoutingEventHandler`
//! (a GC'd cycle). Rust `Arc` cycles leak, and a strong self-referential
//! `Arc<dyn DuplexHostAgent>` would make the agent multi-owner - breaking
//! `Arc::get_mut` so `BaseAgent::invoke(&mut self)` could never be called. The
//! sunk executor/handler therefore store a **`Weak<dyn DuplexHostAgent>`**
//! back-ref (downgraded from the strong `Arc` passed at construction); the
//! agent's `Arc` keeps a single strong owner, so `Arc::get_mut` works in tests
//! and the cycle does not leak. Construction is two-phase ([`build`] then
//! [`init`]) because the back-ref needs `Arc<Self>`.

use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};

use async_trait::async_trait;
use futures::Stream;
use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context::{
    context_engine::ContextEngine, context_engine_config::ContextEngineConfig,
};
use crate::controller::modules::event_queue::EventQueue;
use crate::controller::modules::task_executor::TaskExecutorDependencies;
use crate::controller::schema::controller_output::ControllerOutput;
use crate::controller::schema::controller_output_converter::ControllerOutputConverter;
use crate::controller::schema::event::InputEvent;
use crate::duplexagent::base::{
    DuplexControllerApi, DuplexControllerConfig, DuplexHostAgent, RailRole, WorkerBgHistoryMode,
};
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::duplex_controller::{DuplexController, ParallelControllerStream};
use crate::duplexagent::duplex_delegation_rails::DuplexDelegationRails;
use crate::duplexagent::react::background_completion_policy::ResultDelivery;
use crate::duplexagent::react::react_loop::ReactLoop;
use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use crate::duplexagent::react::react_task_executor::ReActTaskExecutor;
use crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;
use crate::duplexagent::scheduler::routing_event_handler::RoutingEventHandler;
use crate::duplexagent::schema::gated_tool_barge_cancel_support::GatedBargeCancelHandler;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::synthetic_ta_content::InFlightPlaceholderFormatter;
use crate::tools::tool_card::ToolCard;
use crate::store::checkpoint::get_default_checkpointer;
use crate::session::agent_session::{
    AgentCard as SessionAgentCard, AgentSessionApi, TaskScopedAgentSessionApi,
};
use crate::session::session::Session;
use crate::session::stream::{OutputSchema, StreamMode};
use crate::agent_base::ability::{AbilityManager, BaseAbilityManager};
use crate::agent_base::agent_callback_manager::AgentCallbackManager;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::BaseAgent;
use crate::agent_base::prompt_builder::SystemPromptBuilder;
use crate::agent_base::rail::{AgentCallbackEvent, AgentRail, AgentRef};

/// Session-state key carrying the duplex team turn id (`team.turnId`).
///
/// Kept as a literal in `duplexagent` (architecture gates forbid naming
/// `multi_agent`/`multi_agent_bridge` here); `runner::duplex_team` and the
/// P2P manager use the same wire key.
pub(crate) const TEAM_TURN_ID_STATE_KEY: &str = "team.turnId";

/// 根据匹配器、模型和工具处理多轮输入的双工智能体。
///
/// 内置控制器把用户输入提交到 [`SessionEngine`](super::session::SessionEngine)，
/// 并在同一会话中投递工具回执和后续输出。自定义事件处理器或任务执行器
/// 沿用控制器的路由接口。通过 [`BaseAgent`] 接入宿主的智能体生命周期。
pub struct DuplexReActAgent {
    card: AgentCard,
    /// Rail registry + callback firer. The ReactLoop dispatches
    /// BEFORE_INVOKE / BEFORE_MODEL_CALL / AFTER_MODEL_CALL / tool-call /
    /// exception events through this manager (B5b: previously rails were
    /// inert - `register_rail` was a no-op and the loop fired with
    /// `firer=None`). Mirrors singleagent `ReActAgent.callback_manager`.
    callback_manager: AgentCallbackManager,
    /// The real ability registry. The controller holds an `Arc` clone of the
    /// SAME manager (not a separate placeholder): the controller builds the
    /// task scheduler, and the scheduler's execute pipeline resolves the
    /// async-task result sink from this manager (see
    /// [`TaskExecutePipeline`](crate::duplexagent::scheduler::task_execute_pipeline)),
    /// so agent-side `set_mcp_async_task_result_sink_shared` and the sink
    /// consumers must see one instance. The executor resolves abilities from
    /// this host via `get_ability_manager` (mirroring java's `ownerAgent`
    /// shadowing `deps.abilityManager`), i.e. the same manager again.
    duplex_ability_manager: Arc<DuplexAbilityManager>,
    /// Most recently applied config snapshot (mirrors java `config` field).
    /// The controller owns the live config (`Arc<RwLock<…>>`); this snapshot
    /// backs `get_config` / `merge_controller_config`. Held under an
    /// `Arc<RwLock<…>>` so the JNI `configure` path can write it via a shared
    /// `&self` (2c-β-2: `Arc::get_mut` is blocked by the `init()`-stashed
    /// `Weak` back-refs, same impedance as `register_rail`; the internal-mutex
    /// inbox sidesteps it).
    config: Arc<RwLock<DuplexControllerConfig>>,
    controller: Arc<DuplexController>,
    runtime_config: ReactRuntimeConfig,
    react_loop: Arc<ReactLoop>,
    /// Built-in delegation rails installed by [`DuplexDelegationRails::apply_to`]
    /// (mirrors Java `autoDelegationRails`). Raw data-pointer keys into the
    /// callback manager's `shared_rails` store; unregistered + cleared on
    /// reconfigure for idempotency. Held under a `Mutex` because
    /// `configure_shared`/`apply_to` write through `&self`.
    auto_delegation_rails: Mutex<Vec<usize>>,
}

impl DuplexReActAgent {
    /// Two-phase ctor (phase 2 - see [`new`]). Builds the agent + controller +
    /// react loop but does NOT wire the `RoutingEventHandler` / `ReActTaskExecutor`
    /// (those need `Arc<Self>` for the host back-ref). [`init`] wires them.
    async fn build(
        card: AgentCard,
        runtime_config: ReactRuntimeConfig,
        context_engine_config: Option<ContextEngineConfig>,
    ) -> Result<Self, BaseError> {
        let config = DuplexControllerConfig::default();
        let engine_config = context_engine_config.unwrap_or_default();
        let context_engine = ContextEngine::new(engine_config);
        // java `applySharedBufferLockFlag()` - documented no-op: rust uses
        // `Arc<Mutex>` for shared buffer access, so the java
        // `SessionSharedBufferLock` flag has no rust equivalent.
        // The ability manager is created ONCE here and shared: this agent keeps
        // one Arc clone (host-side routing + sink setter) and the controller
        // keeps another (task scheduler sink resolution).
        let duplex_ability_manager = Arc::new(DuplexAbilityManager::new());
        let controller = DuplexController::new(
            card.clone(),
            config.clone(),
            Arc::clone(&duplex_ability_manager),
            context_engine,
        )
        .await;
        let react_loop =
            Arc::new(ReactLoop::new(runtime_config.clone()).map_err(|e| {
                build_error(StatusCode::Error, format!("ReactLoop init failed: {e}"))
            })?);
        let callback_manager = AgentCallbackManager::new(card.id());
        Ok(Self {
            card,
            callback_manager,
            duplex_ability_manager,
            config: Arc::new(RwLock::new(config)),
            controller: Arc::new(controller),
            runtime_config,
            react_loop,
            auto_delegation_rails: Mutex::new(Vec::new()),
        })
    }

    /// Phase 2 - wire the host back-referencing handlers. Needs `Arc<Self>` to
    /// hand the executor/handler an `Arc<dyn DuplexHostAgent>` back-ref.
    async fn init(self: &Arc<Self>) -> Result<(), BaseError> {
        let owner: Arc<dyn DuplexHostAgent> = Arc::clone(self) as Arc<dyn DuplexHostAgent>;
        // Bind the host back-ref on the controller: progress publishers resolve
        // custom U* formatters via `controller.host_agent()` (rust equivalent
        // of Java's `Runner.resourceMgr().getAgent(cardId)` reverse lookup).
        self.controller.bind_host_agent(Arc::downgrade(&owner));

        // ReActTaskExecutor - `new` discards deps.config/ability_manager/event_queue
        // (it reads only task_manager + context_engine from deps; the ability
        // manager comes from the host). event_queue is a placeholder.
        let deps = TaskExecutorDependencies {
            config: self.controller.config().base.clone(),
            // Discarded by ReActTaskExecutor (abilities come from the host);
            // deps wants Arc<Mutex<BaseAbilityManager>>, so a fresh placeholder
            // is passed and dropped with `deps` here.
            ability_manager: Arc::new(tokio::sync::Mutex::new(BaseAbilityManager::new())),
            context_engine: Arc::clone(self.controller.context_engine()),
            task_manager: self.controller.task_manager(),
            event_queue: Arc::new(EventQueue::new(self.controller.config().base.clone())),
        };
        let executor: Arc<dyn DuplexTaskExecutor> = Arc::new(ReActTaskExecutor::new(
            deps,
            Arc::clone(&self.react_loop),
            Arc::clone(&owner),
        ));
        let native_executor = Arc::downgrade(&executor);
        self.controller
            .add_task_executor(ReActTaskExecutor::TASK_TYPE, executor)
            .await;

        // RoutingEventHandler - `set_event_handler` auto-sets the matcher
        // registry + `share_config` (java does both explicitly before
        // `setEventHandler`; rust folds them in).
        let handler = RoutingEventHandler::new(
            Arc::clone(&self.react_loop),
            Arc::clone(&owner),
            self.controller.config_arc(),
            Arc::clone(self.controller.context_engine()),
            self.controller.task_manager(),
            self.controller.task_scheduler(),
        );
        let handler: Arc<dyn crate::controller::modules::event_handler::EventHandler> =
            Arc::new(handler);
        let bridge = super::session_bridge::SessionBridge::new(
            Arc::downgrade(self),
            native_executor,
            Arc::downgrade(&handler),
        );
        let _ = self
            .controller
            .task_scheduler()
            .session_bridge
            .set(Arc::new(bridge));
        self.controller.set_event_handler(handler).await;

        // java `controller.wireUaAtomicity(reactLoop)`.
        self.controller
            .wire_ua_atomicity(Some(self.react_loop.as_ref()))
            .await;
        Ok(())
    }

    /// 仅取消宿主指定的轮次，避免同会话的新输入被旧轮次的取消误伤。
    pub(crate) async fn cancel_host_turn(&self, session_id: &str, turn_id: &str) -> bool {
        if let Some(bridge) = self.controller.task_scheduler().session_bridge.get() {
            return bridge.cancel_host_turn(session_id, turn_id) || bridge.native(self).await;
        }
        false
    }

    /// Construct a fully-wired agent. Returns `Arc<Self>` (the host back-ref
    /// requires the agent to be `Arc`-shared).
    pub async fn new(
        card: AgentCard,
        runtime_config: ReactRuntimeConfig,
        context_engine_config: Option<ContextEngineConfig>,
    ) -> Result<Arc<Self>, BaseError> {
        let agent = Arc::new(Self::build(card, runtime_config, context_engine_config).await?);
        agent.init().await?;
        Ok(agent)
    }

    /// The wrapped duplex controller (callers use this for `stream`/`invoke`).
    pub fn controller(&self) -> &Arc<DuplexController> {
        &self.controller
    }

    /// The react loop.
    pub fn react_loop(&self) -> &Arc<ReactLoop> {
        &self.react_loop
    }

    /// The runtime config.
    pub fn runtime_config(&self) -> &ReactRuntimeConfig {
        &self.runtime_config
    }

    /// The shared context engine (owned by the controller; exposed for parity
    /// with java `getContextEngine()`).
    pub fn context_engine(&self) -> Arc<tokio::sync::Mutex<ContextEngine>> {
        Arc::clone(self.controller.context_engine())
    }

    /// The duplex ability manager (the real registry). Shared with the
    /// controller (which hands it to the scheduler pipeline for async-task
    /// result sink resolution) - callers get `&DuplexAbilityManager` through
    /// the `Arc` so JNI's UFCS `AbilityManager::execute(...)` site stays valid.
    pub fn duplex_ability_manager(&self) -> &DuplexAbilityManager {
        &self.duplex_ability_manager
    }

    /// Release a session's resources. Mirrors java `releaseSession(sessionId)`:
    /// unsubscribe the controller's event queue for this (agent, session) pair
    /// and clear persisted state via the default checkpointer.
    pub async fn release_session(&self, session_id: &str) {
        if let Some(bridge) = self.controller.task_scheduler().session_bridge.get() {
            bridge.release(session_id).await;
        }
        self.controller
            .event_queue()
            .unsubscribe(self.card.id(), session_id)
            .await;
        let cp = get_default_checkpointer();
        if let Err(e) = cp.release(session_id).await {
            log::warn!(
                "release_session({}): checkpointer release failed: {}",
                session_id,
                e.message()
            );
        }
    }

    /// Batch-execute via the controller + convert to the invoke-result contract.
    /// Mirrors java `invokeController` -> `ControllerOutputConverter.toInvokeResult`.
    /// `pub` so the JNI bridge can call it via `&self` (the trait `invoke` is
    /// `&mut self` only for ceremony - this body does not mutate `self`).
    pub async fn invoke_controller(
        &self,
        inputs: Value,
        session: &Session,
    ) -> Result<ControllerOutput, BaseError> {
        let input_event = InputEvent::from_user_input(inputs.clone())?;
        let agent_session = self.to_agent_session(session);
        // Seed deviceId (and cms.deviceId) from inputs so DA Context Hub /
        // DemoA2aScopeRail work when Java NaviAgent.captureFromInputs is skipped.
        seed_session_scope_from_inputs(agent_session.get_inner(), &inputs);
        self.controller
            .clone()
            .invoke(input_event, agent_session)
            .await
    }

    /// Stream via the controller. The real duplex streaming path (jni callers
    /// use this rather than the [`BaseAgent::stream`] stub). Stamps the deferred
    /// A2A task id onto the input-event metadata when present (mirrors java
    /// `stream`'s `InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID`
    /// branch).
    pub async fn stream(
        self: &Arc<Self>,
        inputs: Value,
        session: Arc<TaskScopedAgentSessionApi>,
        stream_modes: Option<Vec<StreamMode>>,
    ) -> Result<ParallelControllerStream, BaseError> {
        let mut input_event = InputEvent::from_user_input(inputs)?;
        // Stamp the deferred-A2A task id from the original user-input object
        // onto the input-event metadata (mirrors java `stream`'s
        // `InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID` branch;
        // java reads the input Map, not the event metadata - see
        // [`Self::stamp_deferred_a2a_task_id`]).
        self.stamp_deferred_a2a_task_id(&mut input_event);
        self.controller
            .clone()
            .stream(input_event, session, stream_modes)
            .await
    }

    /// JNI-friendly `&self` stream entry. The inherent [`Self::stream`] takes
    /// `self: &Arc<Self>` (so it can be called on a shared agent), but the JNI
    /// registry stores `Arc<tokio::sync::Mutex<DuplexReActAgent>>` and a
    /// `MutexGuard` only yields `&Self` - not `&Arc<Self>`. This helper mirrors
    /// [`Self::stream`]'s body with a `&self` receiver: it builds the agent
    /// session from a [`Session`] (via the private [`Self::to_agent_session`]),
    /// stamps the deferred-A2A task id, and streams via a cloned controller
    /// `Arc`. The returned [`ParallelControllerStream`] holds its own
    /// `Arc<DuplexController>`, so it outlives the `&self` borrow and the JNI
    /// caller can drain it (`next().await`) after dropping the lock.
    pub async fn stream_via_controller(
        &self,
        inputs: Value,
        session: &Session,
        stream_modes: Option<Vec<StreamMode>>,
    ) -> Result<ParallelControllerStream, BaseError> {
        let mut input_event = InputEvent::from_user_input(inputs.clone())?;
        self.stamp_deferred_a2a_task_id(&mut input_event);
        let agent_session = self.to_agent_session(session);
        // JNI stream / streamCb create a fresh Session; to_agent_session builds a
        // separate AgentSessionApi. This API is what ReactLoop actually sees, so
        // it needs the OUTPUT writer for `model.stream()`.
        //
        // Two callers with OPPOSITE requirements share this entry, and
        // `stream_modes` is what tells them apart:
        //
        // * `Some(modes)` — the A2A server executor (`a2a_server_executor.rs`
        //   passes `Some(vec![Output])`). This is a remote (DA) agent, and Java
        //   `ReactLoop.prepareLlmStreamingSession` forbids agent-events here
        //   verbatim: "enabling agent-events on remote agents leaks
        //   AgentStreamEvent strings into A2A artifacts and can race stream
        //   teardown before input_required is emitted". With the flag on,
        //   `write_stream_chunk` fans every token out twice — an `llm_output`
        //   OutputSchema frame AND an `agent_stream_event` TEXT_BLOCK_DELTA —
        //   and `map_controller_chunk` maps BOTH to `artifact_delta`, so SA
        //   received every delta twice (「为你为你找到多个找到多个」) plus a
        //   spurious `▶ 调用 <tool>` from TOOL_CALL_START.
        //
        // * `None` — the SA-side JNI entries (`duplex_native_stream` /
        //   `duplex_native_stream_cb`). This is the frontend SSE path, Java's
        //   only `prepareStreamingSession` caller (`SystemAgentService`), and it
        //   REQUIRES agent-events: `remote_a2a_stream_bridge::bind` takes its
        //   emitter from this session, so with the flag off `nativeHasEmitter`
        //   returns false and every DA→SA delta is dropped with
        //   `forwardHostEvent skip reason=no_emitter` — the navi-agent tool
        //   column never renders at all.
        //
        // Do NOT collapse these two into one mode; the earlier OUTPUT-only fix
        // killed the tool column on the SA path.
        //
        // Also seed deviceId from inputs onto env/state (pure-Java path gets this
        // via SystemAgentSession + DemoA2aScopeBridge; Rust A2A skips NaviAgent).
        seed_session_scope_from_inputs(agent_session.get_inner(), &inputs);
        match stream_modes.as_deref() {
            Some(modes) if !modes.is_empty() => {
                crate::duplexagent::stream::agent_stream_session_support::ensure_stream_modes(
                    agent_session.get_inner(),
                    modes,
                );
                log::info!(
                    "[BARGE-ATTR] ensure_stream_modes({:?}) sessionId={} (stream_via_controller; agent-events off — remote DA)",
                    modes,
                    agent_session.session_id()
                );
            }
            _ => {
                crate::duplexagent::stream::agent_stream_session_support::prepare_streaming_session(
                    agent_session.get_inner(),
                );
                log::info!(
                    "[BARGE-ATTR] prepare_streaming_session sessionId={} (stream_via_controller; agent-events ON — SA frontend SSE / tool column)",
                    agent_session.session_id()
                );
            }
        }
        self.controller
            .clone()
            .stream(input_event, agent_session, stream_modes)
            .await
    }

    /// Stamp the deferred-A2A task id from the original user-input object onto
    /// the input-event metadata (mirrors java `stream`'s metadata branch). The
    /// id is read from the first JSON input frame when the user input was a Map.
    fn stamp_deferred_a2a_task_id(&self, input_event: &mut InputEvent) {
        use crate::controller::schema::data_frame::DataFrame;
        let Some(DataFrame::Json { data }) = input_event.input_data.first() else {
            return;
        };
        let Some(id_val) = data.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID)
        else {
            return;
        };
        let id_str = match id_val {
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        if id_str.trim().is_empty() {
            return;
        }
        let metadata = input_event
            .base
            .metadata
            .get_or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(m) = metadata {
            m.insert(
                InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID.to_string(),
                Value::String(id_str),
            );
        }
    }

    /// Convert a `Session` to an `Arc<TaskScopedAgentSessionApi>`. Mirrors java
    /// `toAgentSession(session)`. Java's `instanceof TaskScopedAgentSessionApi` /
    /// `instanceof AgentSessionApi` upcasts are dynamic; rust `Session` is a
    /// concrete struct (never already-an-`AgentSessionApi`), so this always
    /// builds a fresh agent session from the session id + card - the java
    /// fallback `TaskScopedAgentSessionApi.create(sessionId, null, card)`.
    fn to_agent_session(&self, session: &Session) -> Arc<TaskScopedAgentSessionApi> {
        let session_card = SessionAgentCard::Base(self.card.base.clone());
        let asa = AgentSessionApi::new(Some(session.get_session_id()), None, session_card);
        // P5: carry the team turn id onto the task-scoped session so the
        // ReactLoop's tool dispatch can put it on P2P envelopes. The source
        // session is the one `DuplexTeamAgent`/`MessageRouter` seeded.
        if let Some(turn_id) = session.get_state(TEAM_TURN_ID_STATE_KEY) {
            let mut state = std::collections::HashMap::new();
            state.insert(TEAM_TURN_ID_STATE_KEY.to_string(), turn_id);
            asa.update_state(state);
        }
        Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(asa)))
    }

    /// Merge a config `Map` into a new `DuplexControllerConfig` starting from
    /// the current snapshot. Mirrors java `mergeControllerConfig(Map)` (which
    /// uses `java.beans.Introspector` reflection). Rust replaces the reflection
    /// with explicit field dispatch over snake_case keys (rust convention; java
    /// bean property names are camelCase - callers pass snake_case). Unknown
    /// keys are logged + ignored (java warning). Java's `instanceof
    /// ControllerConfig` full-replace branch is java-only (rust `configure`
    /// receives a `Value`, always merged as a map).
    fn merge_controller_config(&self, map: &Map<String, Value>) -> DuplexControllerConfig {
        let mut merged = self
            .config
            .read()
            .expect("DuplexReActAgent config lock poisoned")
            .clone();
        for (key, value) in map {
            if !apply_config_field(&mut merged, key, value) {
                log::warn!("Ignoring unknown ControllerConfig property: {key}");
            }
        }
        merged
    }

    /// java `applySharedBufferLockFlag()` - **documented no-op**. Rust uses
    /// `Arc<Mutex>` for shared buffer access; the java
    /// `SessionSharedBufferLock` flag / `DuplexControllerConfigSupport
    /// .isSessionSharedBufferLockEnabled` has no rust equivalent (rust's
    /// concurrency model does not need the flag). Retained for ctor/configure
    /// parity + as a hook if a lock flag is ever introduced.
    fn apply_shared_buffer_lock_flag(&self) {}
}

/// Bind inbound `deviceId` onto the agent session env + `cms.deviceId` state.
/// Mirrors what demo `DemoA2aScopeRail` / `NaviAgent.captureFromInputs` do on the
/// pure-Java path so Context Hub rails can resolve a device without the bridge.
fn seed_session_scope_from_inputs(session: &AgentSessionApi, inputs: &Value) {
    let Some(device_id) = inputs
        .get("deviceId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
    else {
        return;
    };
    session
        .get_inner()
        .config()
        .set_env("deviceId", Value::String(device_id.clone()));
    let mut state = std::collections::HashMap::new();
    // Must match demo `CmsFactScope.DEVICE_ID_STATE_KEY`.
    state.insert("cms.deviceId".to_string(), Value::String(device_id));
    session.update_state(state);
}

/// Apply one config entry to `config`. Returns `true` if the key is recognized
/// (the value may still be ignored on a type-mismatch, logged). Replaces java's
/// `Introspector` property-descriptor dispatch.
fn apply_config_field(config: &mut DuplexControllerConfig, key: &str, value: &Value) -> bool {
    macro_rules! set_field {
        ($field:expr, $ty:ty) => {
            match serde_json::from_value::<$ty>(value.clone()) {
                Ok(v) => $field = v,
                Err(_) => log::warn!("ControllerConfig property `{key}` type-mismatch, ignored"),
            }
        };
    }
    match key {
        // base ControllerConfig fields
        "max_concurrent_tasks" => set_field!(config.base.max_concurrent_tasks, u32),
        "schedule_interval" => set_field!(config.base.schedule_interval, f64),
        "task_timeout" => set_field!(config.base.task_timeout, Option<f64>),
        "default_task_priority" => set_field!(config.base.default_task_priority, i32),
        "default_task_type" => match serde_json::from_value::<String>(value.clone()) {
            Ok(v) => {
                if let Err(e) = config.set_default_task_type(&v) {
                    log::warn!("ControllerConfig default_task_type rejected: {e}");
                }
            }
            Err(_) => log::warn!("ControllerConfig property `{key}` type-mismatch, ignored"),
        },
        "enable_task_persistence" => set_field!(config.base.enable_task_persistence, bool),
        "event_queue_size" => set_field!(config.base.event_queue_size, u32),
        "event_timeout" => set_field!(config.base.event_timeout, f64),
        "enable_intent_recognition" => set_field!(config.base.enable_intent_recognition, bool),
        "intent_llm_id" => set_field!(config.base.intent_llm_id, Option<String>),
        "intent_confidence_threshold" => {
            set_field!(config.base.intent_confidence_threshold, f64)
        }
        "intent_type_list" => set_field!(config.base.intent_type_list, Vec<String>),
        // duplex fields
        "enable_parallel_coordination" => {
            set_field!(config.enable_parallel_coordination, bool)
        }
        "enable_immediate_matcher_tool_dispatch" => {
            set_field!(config.enable_immediate_matcher_tool_dispatch, bool)
        }
        "allow_parallel_session_queries" => {
            set_field!(config.allow_parallel_session_queries, bool)
        }
        "enable_session_ua_atomicity" => {
            set_field!(config.enable_session_ua_atomicity, bool)
        }
        "enable_in_flight_delegation_placeholder" => {
            set_field!(config.enable_in_flight_delegation_placeholder, bool)
        }
        "enable_background_completion_event" => {
            set_field!(config.enable_background_completion_event, bool)
        }
        // Newly-bridged fields: snake_case wire keys (rust contract; the Java
        // side serializes via SNAKE_MAPPER, which turns the camelCase fields
        // into snake_case keys — empirically verified).
        "rail_role" => set_field!(config.rail_role, RailRole),
        "worker_bg_history_mode" => set_field!(config.worker_bg_history_mode, WorkerBgHistoryMode),
        "enable_mcp_input_resp" => set_field!(config.enable_mcp_input_resp, bool),
        _ => return false,
    }
    true
}

impl DuplexReActAgent {
    /// `&self` variant of [`BaseAgent::register_rail`] for the duplex JNI
    /// late-registration path. The duplex registry stores
    /// `Arc<DuplexReActAgent>` with no inner `Mutex`, so the trait
    /// `register_rail(&mut self, ...)` is served by `take` + `Arc::get_mut`
    /// + re-insert — but `init()` stashed a `Weak` back-ref into the
    /// controller's executor/handler (cycle break), and `Arc::get_mut` returns
    /// `None` while any `Weak` points at the `Arc` (regardless of
    /// `strong_count`), so `&mut self` is unreachable at registration time.
    /// This entry inits the rail + stores it via the callback manager's
    /// internal-`Mutex` inbox
    /// ([`AgentCallbackManager::register_rail_shared`]) — reachable with
    /// `&self`, no `Arc::get_mut`. Mirrors `register_rail`'s init + store;
    /// the `rail.tools()` fold into `duplex_ability_manager` is deferred to a
    /// later 2c-β cut (it needs `&mut duplex_ability_manager`, which has the
    /// same `Arc::get_mut` impedance — see `.plan-phase2d-spike-results.md`).
    pub async fn register_rail_shared(
        &self,
        mut rail: Box<dyn crate::agent_base::rail::AgentRail>,
    ) -> Result<(), BaseError> {
        rail.init(self as &dyn crate::agent_base::rail::AgentRef);
        // Fold the rail's tools into the ability manager via the `&self`
        // shared inbox (the `&mut` `add` path is unreachable at late
        // registration — `init()`'s `Weak` back-refs block `Arc::get_mut`).
        // Tool *instances* stay on the java `Runner.resourceMgr()`; the card
        // schema reaches `list_tool_info` so the LLM sees the tool.
        for tool in rail.tools() {
            self.duplex_ability_manager.add_tool_shared(tool);
        }
        self.callback_manager.register_rail_shared(rail).await;
        Ok(())
    }

    /// Tracked variant of [`Self::register_rail_shared`] for built-in delegation
    /// rails: registers AND records the rail's raw key in `auto_delegation_rails`
    /// so [`Self::clear_auto_delegation_rails`] can drop it on reconfigure
    /// (mirrors Java `applyStandardDelegationRails` appending to
    /// `autoDelegationRails`). Used by [`DuplexDelegationRails::apply_to`].
    pub async fn auto_register_rail_shared(
        &self,
        mut rail: Box<dyn AgentRail>,
    ) -> Result<(), BaseError> {
        rail.init(self as &dyn crate::agent_base::rail::AgentRef);
        // Fold the rail's tools into the shared inbox too (mirrors
        // `register_rail_shared`).
        for tool in rail.tools() {
            self.duplex_ability_manager.add_tool_shared(tool);
        }
        // register_rail_shared returns the stored `Arc`'s data pointer (not the
        // Box's - `Arc::from(Box)` reallocates) - the only identity that later
        // `clear_auto_delegation_rails`'s unregister can match.
        let key = self.callback_manager.register_rail_shared(rail).await;
        self.auto_delegation_rails.lock().unwrap().push(key);
        Ok(())
    }

    /// Unregister + clear the built-in delegation rails installed by a previous
    /// configure (mirrors Java `applyStandardDelegationRails`'s leading
    /// unregister loop). Called at the top of `configure_shared` so reconfigure
    /// is idempotent and does not accumulate duplicate auto rails.
    pub async fn clear_auto_delegation_rails(&self) {
        let keys = std::mem::take(&mut *self.auto_delegation_rails.lock().unwrap());
        for key in &keys {
            self.callback_manager
                .unregister_rail_shared_by_key(*key)
                .await;
        }
        log::debug!(
            "[duplex-runtime] cleared {} auto delegation rail(s) agent={}",
            keys.len(),
            self.card().id()
        );
    }

    /// `&self` variant of [`BaseAgent::ability_manager_mut().add`] for the
    /// duplex JNI late-registration path. Same `Arc::get_mut` impedance as
    /// [`Self::register_rail_shared`] — the `init()`-stashed `Weak` back-refs
    /// block `&mut self` on the `duplex_ability_manager`, so the trait `&mut`
    /// `add(card)` is unreachable at registration time. This entry stores the
    /// card's schema under the ability manager's internal-`Mutex` inbox; the
    /// ReactLoop's `list_tool_info` drains a snapshot (merged with `base`) so
    /// the LLM sees the tool. Tool *instances* stay on the java
    /// `Runner.resourceMgr()`; dispatch bridge is a later cut.
    pub async fn add_tool_shared(&self, card: ToolCard) -> Result<(), BaseError> {
        self.duplex_ability_manager.add_tool_shared(card);
        Ok(())
    }

    /// `&self` counterpart of [`Self::add_tool_shared`]: drop a late-registered
    /// tool card so `list_tool_info` (and therefore the LLM's tool list) stops
    /// advertising it. Used when a rail carrying the card is unregistered.
    ///
    /// @return true when the card was present and removed
    pub fn remove_tool_shared(&self, name: &str) -> bool {
        self.duplex_ability_manager.remove_tool_shared(name)
    }

    /// `&self` exposure entries for late remote-agent cards — same
    /// `Arc::get_mut` impedance as [`Self::add_tool_shared`]. The card lands in
    /// the ability manager's shared agent-card inbox, which (unlike the tool
    /// inbox) is bridged into dispatch: `Ability::Agent(card)` resolves
    /// `card.id()` as the remote-agent registry key for the direct A2A path.
    pub async fn add_agent_shared(&self, card: AgentCard) -> Result<(), BaseError> {
        self.duplex_ability_manager.add_agent_shared(card);
        Ok(())
    }

    /// Remove a late-exposed remote-agent card by its tool name (the inbox key).
    pub async fn remove_agent_shared(&self, tool_name: &str) -> Result<(), BaseError> {
        self.duplex_ability_manager.remove_agent_shared(tool_name);
        Ok(())
    }

    /// `&self` variant of [`BaseAgent::configure`] for the duplex JNI path.
    /// Same `Arc::get_mut` impedance as [`Self::register_rail_shared`] — the
    /// `init()`-stashed `Weak` back-refs block the trait `&mut self` configure.
    /// This entry writes the merged config under the `Arc<RwLock<…>>` field
    /// (internal mutability, no `Arc::get_mut`), then propagates to the
    /// controller (`set_config` / `wire_ua_atomicity`, both `&self`) — the
    /// controller already uses an internal `Arc<RwLock<…>>` for its live config.
    pub async fn configure_shared(&self, config: Value) -> Result<(), BaseError> {
        // java: `instanceof ControllerConfig` -> replace; `instanceof Map` ->
        // merge. Rust `configure` receives a `Value`; an object is treated as a
        // partial merge (the typed-replace branch is provided by the dedicated
        // [`Self::configure_with_config`] — java chooses via `instanceof`, rust
        // provides two entry points since it has no runtime type dispatch).
        if let Value::Object(map) = &config {
            let merged = self.merge_controller_config(map);
            self.apply_configured_config(merged).await?;
        }
        Ok(())
    }

    /// Full-replace configure with an already-built `DuplexControllerConfig` —
    /// the rust counterpart of java's `instanceof ControllerConfig` branch
    /// (which replaces the config wholesale instead of merging a Map).
    pub async fn configure_with_config(
        &self,
        config: DuplexControllerConfig,
    ) -> Result<(), BaseError> {
        self.apply_configured_config(config).await
    }

    /// Full-replace configure from a JSON object — serializes the whole snapshot
    /// (defaults + all duplex fields included), deserializes into
    /// `DuplexControllerConfig`, then applies. Closest rust analogue to java's
    /// transform-less `instanceof ControllerConfig` replace without a typed
    /// local.
    pub async fn configure_from_json(&self, config: &Value) -> Result<(), BaseError> {
        let parsed =
            serde_json::from_value::<DuplexControllerConfig>(config.clone()).map_err(|e| {
                build_error(
                    StatusCode::Error,
                    format!("invalid DuplexControllerConfig: {e}"),
                )
            })?;
        self.apply_configured_config(parsed).await
    }

    /// Shared tail of all configure entries: idempotent rail reset, store the
    /// snapshot, propagate to the controller, install the built-in delegation
    /// rails (mirrors java `configure` body + `applyStandardDelegationRails`).
    async fn apply_configured_config(
        &self,
        merged: DuplexControllerConfig,
    ) -> Result<(), BaseError> {
        // Idempotent reconfigure: drop the auto rails from any previous
        // configure before installing fresh ones (mirrors Java
        // `applyStandardDelegationRails`'s unregister-then-clear).
        self.clear_auto_delegation_rails().await;
        *self
            .config
            .write()
            .expect("DuplexReActAgent config lock poisoned") = merged.clone();
        self.controller.set_config(merged.clone()).await;
        self.apply_shared_buffer_lock_flag();
        self.controller
            .wire_ua_atomicity(Some(self.react_loop.as_ref()))
            .await;
        // Install the built-in delegation rails from the merged config
        // (McpInputRespRail / BackgroundHistoryRail / TaskScopedModelFilterRail)
        // — mirrors extension `applyStandardDelegationRails` (de-scattered from
        // this method into `DuplexDelegationRails`, including the rail install
        // order: worker UA history first, then MCP, then parallel —
        // the platform priority-12 tie between history and MCP is resolved by
        // registration order, matching gold's `registerRail` sequence).
        // Host/worker delegation rails are sunk into the core tool path (see
        // `duplex_delegation_rails.rs` module doc).
        DuplexDelegationRails::apply_to(self, &merged).await
    }
}

#[async_trait]
impl BaseAgent for DuplexReActAgent {
    fn card(&self) -> &AgentCard {
        &self.card
    }

    fn ability_manager(&self) -> &BaseAbilityManager {
        self.duplex_ability_manager.base()
    }

    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        Arc::get_mut(&mut self.duplex_ability_manager)
            .expect("duplex ability manager Arc must be uniquely owned")
            .base_mut()
    }

    fn prompt_builder(&self) -> &SystemPromptBuilder {
        // Duplex path uses no SystemPromptBuilder (the react loop owns prompting).
        panic!("DuplexReActAgent does not use SystemPromptBuilder");
    }

    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        panic!("DuplexReActAgent does not use SystemPromptBuilder");
    }

    async fn register_rail(
        &mut self,
        mut rail: Box<dyn crate::agent_base::rail::AgentRail>,
    ) -> Result<(), BaseError> {
        // B5b: duplex rails register into the agent's callback manager - the
        // firer the ReactLoop dispatches BEFORE_INVOKE / BEFORE_MODEL_CALL /
        // AFTER_MODEL_CALL / tool-call / exception events through. Mirrors
        // singleagent `ReActAgent::register_rail`: init the rail with the host
        // agent (`AgentRef`), fold the rail's tools into the ability manager,
        // then store the rail. (Previously a no-op -> rails were inert.)
        rail.init(self as &dyn crate::agent_base::rail::AgentRef);
        for tool in rail.tools() {
            Arc::get_mut(&mut self.duplex_ability_manager)
                .expect("duplex ability manager Arc must be uniquely owned")
                .add(tool);
        }
        self.callback_manager.register_rail(rail);
        Ok(())
    }

    /// Firer backing the ReactLoop's `agent.fire_callback_event(...)` calls
    /// (e.g. `fire_before_invoke`). Delegates to the callback manager so
    /// registered rails actually dispatch. Mirrors singleagent
    /// `ReActAgent::fire_callback_event`.
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut crate::agent_base::rail::AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(self.callback_manager.execute(event, ctx))
    }

    /// The callback manager backing this agent's rail registry.
    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        &self.callback_manager
    }

    fn agent_callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        &mut self.callback_manager
    }

    async fn invoke(
        &mut self,
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        let session = session.ok_or_else(|| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                "session is required",
            )
        })?;
        let output = self.invoke_controller(inputs, &session).await?;
        Ok(ControllerOutputConverter::to_invoke_result(Some(&output)))
    }

    fn stream(
        self: Box<Self>,
        _inputs: Value,
        _session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        // Real duplex streaming goes through `controller().stream()` (inherent),
        // which returns a `ParallelControllerStream` - a different shape than the
        // BaseAgent stream channel. The trait method is retained for trait
        // completeness; callers should use the inherent `stream` / `controller().stream()`.
        // This drops the owned agent and returns an empty stream.
        drop(self);
        Box::pin(futures::stream::empty())
    }

    async fn configure(&mut self, config: Value) -> Result<(), BaseError> {
        // java: `instanceof ControllerConfig` -> replace; `instanceof Map` -> merge.
        // Rust `configure` receives a `Value`; treat an object as a partial merge
        // (the typed-replace branch is java-only - rust callers go through Value).
        // Delegates to [`Self::configure_shared`] so the `&mut` trait path and the
        // JNI `&self` path share one implementation.
        self.configure_shared(config).await
    }

    fn get_config(&self) -> Value {
        serde_json::to_value(&*self.config.read().expect("config lock poisoned"))
            .unwrap_or(Value::Null)
    }
}

impl DuplexHostAgent for DuplexReActAgent {
    // Java `DuplexReActAgent` overrides the deprecated
    // `getGatedToolCancelTaFormatter` / `getBargeGatedCancelHook` to read the
    // (deprecated) runtime-config fields, defaulting to
    // `GatedToolCancelTaFormatter.DEFAULT` / `null`. Rust does not port those
    // two deprecated config fields (the modern `GatedBargeCancelHandler`
    // surface is what the demo uses), so this impl keeps the trait defaults —
    // the same values Java produces when the deprecated config fields are
    // unset.

    fn get_duplex_controller(&self) -> Option<&dyn DuplexControllerApi> {
        Some(self.controller.as_ref())
    }

    /// Owned controller handle for the mcp.task direct-connection chain
    /// (`assemble_tool_kwargs` populates `AsyncTaskKwargs.controller` from it).
    fn duplex_controller_arc(&self) -> Option<Arc<DuplexController>> {
        Some(Arc::clone(&self.controller))
    }

    fn get_ability_manager(&self) -> &dyn AbilityManager {
        &*self.duplex_ability_manager
    }

    fn get_card(&self) -> &AgentCard {
        &self.card
    }

    fn get_in_flight_placeholder_formatter(&self) -> &dyn InFlightPlaceholderFormatter {
        // java falls back to DEFAULT when runtimeConfig/formatter is null; both
        // are always present in rust (non-Option fields), so the null branch is dead.
        self.runtime_config.in_flight_placeholder_formatter()
    }

    fn get_gated_barge_cancel_handler(&self) -> Option<&dyn GatedBargeCancelHandler> {
        // Mirrors Java `DuplexReActAgent.getGatedBargeCancelHandler()`:
        // runtimeConfig.getGatedBargeCancelHandler() (null when unset).
        self.runtime_config.gated_barge_cancel_handler()
    }

    fn get_progress_query_formatter_source(
        &self,
    ) -> Option<&dyn crate::duplexagent::schema::progress_query_formatter_source::ProgressQueryFormatterSource>
    {
        // Mirrors Java `DuplexReActAgent` exposing its `ReactRuntimeConfig`
        // (a `ProgressQueryFormatterSource`) to progress publishers.
        Some(&self.runtime_config)
    }

    fn publish_background_completion_as_async_summary(&self) -> bool {
        // java: default = DEFAULT.policy.delivery; override from runtimeConfig
        // when present. Rust runtime_config always carries a policy (defaulted to
        // DEFAULT by the builder), so this matches.
        self.runtime_config
            .background_completion_policy()
            .result_delivery()
            == ResultDelivery::AsyncSummary
    }

    #[cfg(feature = "tools-mcp")]
    fn get_mcp_async_task_result_sink(
        &self,
    ) -> Option<Arc<dyn crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink>>
    {
        self.duplex_ability_manager.get_mcp_async_task_result_sink()
    }

    #[cfg(feature = "tools-mcp")]
    fn get_mcp_async_task_prompt_config(
        &self,
    ) -> crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig
    {
        self.duplex_ability_manager
            .get_mcp_async_task_prompt_config()
    }

    fn as_agent_ref(&self) -> Option<&dyn AgentRef> {
        Some(self)
    }

    fn background_completion_policy(
        &self,
    ) -> Option<crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy>
    {
        Some(self.runtime_config.background_completion_policy().clone())
    }

    fn background_completion_query_formatter(
        &self,
    ) -> Option<
        &dyn crate::duplexagent::schema::background_completion_query_formatter::BackgroundCompletionQueryFormatter,
    >{
        // Java resolves via RuntimeConfig / BackgroundCompletionQueryFormatterSource.
        // Without this override the trait default returns None and publish always
        // uses DefaultBackgroundCompletionQueryFormatter ("后台委派已完成：…").
        Some(self.runtime_config.background_completion_query_formatter())
    }
}

impl DuplexReActAgent {
    /// Install the demo async SSE sink (JNI `&self` path after Arc register).
    #[cfg(feature = "tools-mcp")]
    pub fn set_mcp_async_task_result_sink_shared(
        &self,
        sink: Option<
            Arc<dyn crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink>,
        >,
    ) {
        self.duplex_ability_manager
            .set_mcp_async_task_result_sink_shared(sink);
    }

    /// Ability facade - mirrors Java `DuplexReActAgent.setParallelToolExecutionEnabled(bool)`.
    /// `&self` reachable after the agent is `Arc`-shared (the flag is an
    /// `AtomicBool` inside the ability manager).
    pub fn set_parallel_tool_execution_enabled_shared(&self, enabled: bool) {
        self.duplex_ability_manager
            .set_parallel_tool_execution_enabled(enabled);
    }

    /// Ability facade - mirrors Java `DuplexReActAgent.isParallelToolExecutionEnabled()`.
    pub fn is_parallel_tool_execution_enabled_shared(&self) -> bool {
        self.duplex_ability_manager
            .is_parallel_tool_execution_enabled()
    }

    /// Ability facade - mirrors Java `DuplexReActAgent.setDelegateResumeHintTemplate(String)`.
    /// `&self` reachable after the agent is `Arc`-shared (the prompt config is
    /// an internal `Mutex` in the MCP tool adapter).
    pub fn set_delegate_resume_hint_template_shared(
        &self,
        template: impl Into<String>,
    ) -> Result<(), String> {
        self.duplex_ability_manager
            .set_delegate_resume_hint_template(template)
    }

    /// Direct tool-batch execute (benchmark / demos) - mirrors Java
    /// `DuplexReActAgent.executeTools(AgentCallbackContext, Object, Session,
    /// String) -> List<AbilityManager.ToolExecutionEntry>`. Rust `execute` is
    /// async (Java is synchronous); `session` is optional (Java `Session`); the
    /// call routes through the same `AbilityManager::execute` JNI
    /// `duplex_native_execute_tools` calls.
    pub async fn execute_tools(
        &self,
        ctx: &crate::agent_base::rail::AgentCallbackContext<'_>,
        tool_calls: &[crate::models::tool_call::ToolCall],
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Vec<crate::agent_base::ability::ToolExecutionEntry> {
        crate::agent_base::ability::AbilityManager::execute(
            self.duplex_ability_manager(),
            ctx,
            tool_calls,
            session,
            tag,
        )
        .await
    }

    /// Register a matcher on the controller - mirrors Java
    /// `protected final addMatcher(TaskMatcher)` (Java is `protected` for
    /// demo-subclass use; rust exposes it as a public inherent method — rust has
    /// no protected surface, so demo subclasses route matcher registration
    /// through the JNI `duplex_native_add_matcher` or this `&self` entry).
    pub fn add_matcher(&self, matcher: Arc<dyn crate::duplexagent::matcher::TaskMatcher>) -> &Self {
        self.controller.add_matcher(matcher);
        self
    }

    /// Register a matcher with a priority - mirrors Java
    /// `protected final addMatcher(TaskMatcher, int priority)`.
    pub fn add_matcher_with_priority(
        &self,
        matcher: Arc<dyn crate::duplexagent::matcher::TaskMatcher>,
        priority: i32,
    ) -> &Self {
        self.controller.add_matcher_with_priority(matcher, priority);
        self
    }

    /// Build a native rust [`ReActTaskExecutor`] wired like [`Self::init`]. The
    /// JNI composite executor uses this to run `run_from_pending` when a
    /// concurrent-plan pending is stashed in `llm_pending_task_registry`.
    pub fn make_react_task_executor(self: &Arc<Self>) -> Arc<ReActTaskExecutor> {
        let owner: Arc<dyn DuplexHostAgent> = Arc::clone(self) as Arc<dyn DuplexHostAgent>;
        let deps = TaskExecutorDependencies {
            config: self.controller.config().base.clone(),
            ability_manager: Arc::new(tokio::sync::Mutex::new(BaseAbilityManager::new())),
            context_engine: Arc::clone(self.controller.context_engine()),
            task_manager: self.controller.task_manager(),
            event_queue: Arc::new(EventQueue::new(self.controller.config().base.clone())),
        };
        Arc::new(ReActTaskExecutor::new(
            deps,
            Arc::clone(&self.react_loop),
            owner,
        ))
    }

    /// Register a task executor on the controller - mirrors Java
    /// `protected final addTaskExecutor(String, Function<TaskExecutorDependencies,
    /// TaskExecutor>)`. Rust takes the built `Arc<dyn DuplexTaskExecutor>`
    /// (the java builder-function seam is replaced by an already-constructed
    /// executor; the JNI bridge passes executors directly).
    pub async fn add_task_executor(&self, task_type: &str, executor: Arc<dyn DuplexTaskExecutor>) {
        self.controller.add_task_executor(task_type, executor).await;
    }
}

impl AgentRef for DuplexReActAgent {
    // `E3/C1`：与 `agent_base::rail::AgentRef::as_duplex_host_agent` 同行门控
    // （2026-10-10）——该方法属 `duplex_core` 刀，关刀时两边一起消失。
    #[cfg(feature = "duplex_core")]
    fn as_duplex_host_agent(&self) -> Option<&dyn DuplexHostAgent> {
        Some(self)
    }

    fn as_base_agent(&self) -> Option<&dyn BaseAgent> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::react::background_completion_policy::ResultDelivery;
    use crate::duplexagent::duplex_ability_manager::{DuplexAgentToolDispatch, DuplexAbilityManager};
    use crate::models::tool_call::ToolCall;
    use crate::session::session::Session;
    use crate::agent_base::ability::{AbilityManager, ToolExecutionEntry};
    use crate::agent_base::agent_card::AgentCard;
    use crate::agent_base::react_config::ReActConfig;
    use serde_json::json;

    fn test_card() -> AgentCard {
        AgentCard::new("react-ctrl-1", "DuplexReActAgent", "test host")
    }

    fn test_runtime_config() -> ReactRuntimeConfig {
        // ReactLoop::new requires a model_client_config (it builds a `Model`).
        // A known provider + dummy endpoint builds an offline reqwest client
        // (no network call at construction) - see `create_model_client` tests.
        let mut rc = ReActConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    async fn build_agent() -> Arc<DuplexReActAgent> {
        DuplexReActAgent::new(test_card(), test_runtime_config(), None)
            .await
            .expect("agent builds")
    }

    /// P5: the task-scoped session keeps the source session's `team.turnId`.
    #[tokio::test]
    async fn to_agent_session_carries_turn_id() {
        let agent = build_agent().await;
        let session = Session::new(Some("turn-sess"));
        let mut state = std::collections::HashMap::new();
        state.insert(
            TEAM_TURN_ID_STATE_KEY.to_string(),
            serde_json::json!("turn-1"),
        );
        crate::session::SessionApi::update_state(&session, &state).expect("state");
        let agent_session = agent.to_agent_session(&session);
        assert_eq!(
            agent_session.inner_arc().get_state(TEAM_TURN_ID_STATE_KEY),
            Some(serde_json::json!("turn-1"))
        );
    }

    /// P0.2/P0.1 on a real DuplexReActAgent: its shared DuplexAbilityManager
    /// can host P2P worker cards and route them through the agent dispatch
    /// hook after the agent is Arc-shared.
    #[tokio::test]
    async fn duplex_agent_hosts_worker_cards_and_dispatch_hook() {
        let agent = build_agent().await;
        let manager: &DuplexAbilityManager = agent.duplex_ability_manager();
        manager.add_agent_card(AgentCard::new("worker", "worker", "worker"));

        let infos = AbilityManager::list_tool_info(manager);
        assert!(
            infos.iter().any(|info| info.name == "worker"),
            "worker card must be visible to the duplex LLM loop"
        );

        struct Hook;
        #[async_trait]
        impl DuplexAgentToolDispatch for Hook {
            async fn dispatch_agent_tool(
                &self,
                _tool_call: &ToolCall,
                _session: Option<&Session>,
                _tag: Option<&str>,
            ) -> Option<ToolExecutionEntry> {
                Some(ToolExecutionEntry {
                    result: json!({"output": "p2p-ok"}),
                    tool_message: None,
                })
            }
        }
        manager.set_agent_dispatch(Some(Arc::new(Hook)));

        let entry = AbilityManager::execute_single_tool_call(
            manager,
            &ToolCall::new("c1", "worker", "{}"),
            None,
            None,
        )
        .await
        .expect("agent-card dispatch");
        assert_eq!(entry.result["output"], "p2p-ok");
    }

    #[tokio::test]
    async fn new_wires_controller_react_loop_and_executor() {
        let agent = build_agent().await;
        // init() wired the react executor + routing handler + ua atomicity
        // without panic (new() returned Ok); controller + react loop present.
        assert!(agent.controller().config().base.event_queue_size > 0);
        // single strong owner of the agent Arc - the sunk executor/handler hold
        // Weak back-refs (cycle break), so no strong clone escapes init().
        assert_eq!(Arc::strong_count(&agent), 1);
    }

    #[tokio::test]
    async fn duplex_host_agent_surface() {
        let agent = build_agent().await;
        assert_eq!(agent.get_card().id(), "react-ctrl-1");
        assert!(agent.get_duplex_controller().is_some());
        // get_ability_manager returns the DuplexAbilityManager (list_tool_info works).
        let _ = agent.get_ability_manager().list_tool_info();
        // get_in_flight_placeholder_formatter returns the runtime config's formatter.
        let _ = agent.get_in_flight_placeholder_formatter();
        // AgentRef cross-downcasts (java `instanceof` branches) all resolve.
        assert!(agent.as_agent_ref().is_some());
        assert!(agent.as_duplex_host_agent().is_some());
        assert!(agent.as_base_agent().is_some());
    }

    #[tokio::test]
    async fn weak_back_ref_breaks_cycle_on_drop() {
        let weak = {
            let agent = build_agent().await;
            // While the agent lives it is the single strong owner.
            assert_eq!(Arc::strong_count(&agent), 1);
            Arc::downgrade(&agent)
        };
        // After drop the Weak is dead - no leak (the java GC'd cycle is broken).
        assert!(weak.upgrade().is_none());
    }

    #[tokio::test]
    async fn to_agent_session_carries_session_id() {
        let agent = build_agent().await;
        let session = Session::new(Some("sid-123"));
        let agent_session = agent.to_agent_session(&session);
        assert_eq!(agent_session.session_id(), "sid-123");
    }

    /// `stream_via_controller` keys the session prep off `stream_modes`, because
    /// its two callers need opposite things.
    ///
    /// Explicit modes (the A2A executor passes `Some([Output])`) = remote DA:
    /// OUTPUT writer ONLY. Enabling agent-events there (what
    /// `prepare_streaming_session` does) makes `write_stream_chunk` fan every
    /// token out twice — once as `llm_output`, once as an `agent_stream_event`
    /// TEXT_BLOCK_DELTA — and the A2A stream mapper turns BOTH into
    /// `artifact_delta`, so SA sees every delta doubled. Java
    /// `ReactLoop.prepareLlmStreamingSession` forbids it explicitly for remote
    /// agents.
    #[tokio::test]
    async fn remote_da_session_gets_output_writer_but_not_agent_events() {
        use crate::duplexagent::stream::agent_stream_session_support::{
            ensure_stream_modes, has_agent_events, has_output_stream,
        };
        let agent = build_agent().await;
        let session = Session::new(Some("sid-a2a"));
        let agent_session = agent.to_agent_session(&session);
        let inner = agent_session.get_inner();

        // Exactly what `stream_via_controller` does for `Some([Output])`.
        ensure_stream_modes(inner, &[StreamMode::Output]);

        assert!(
            has_output_stream(inner),
            "OUTPUT writer required for model.stream()"
        );
        assert!(
            !has_agent_events(inner),
            "agent-events must stay off on the remote DA path — they leak \
             AgentStreamEvent frames into A2A artifacts and double every delta"
        );
    }

    /// The mirror case: `stream_modes == None` is the SA-side JNI entry
    /// (`duplex_native_stream` / `_cb`), i.e. the frontend SSE path — Java's only
    /// `prepareStreamingSession` caller. Agent-events MUST be on here, because
    /// `remote_a2a_stream_bridge::bind` takes its emitter from this session.
    /// With the flag off, `nativeHasEmitter` returns false and every DA→SA delta
    /// is dropped as `forwardHostEvent skip reason=no_emitter`, so the
    /// navi-agent tool column never renders.
    #[tokio::test]
    async fn sa_frontend_session_gets_agent_events_for_the_tool_column() {
        use crate::duplexagent::stream::agent_stream_session_support::{
            has_agent_events, has_output_stream, prepare_streaming_session,
        };
        let agent = build_agent().await;
        let session = Session::new(Some("sid-sa"));
        let agent_session = agent.to_agent_session(&session);
        let inner = agent_session.get_inner();

        // Exactly what `stream_via_controller` does for `None`.
        prepare_streaming_session(inner);

        assert!(
            has_output_stream(inner),
            "OUTPUT writer required for model.stream()"
        );
        assert!(
            has_agent_events(inner),
            "agent-events must stay ON for the SA frontend path — the remote \
             tool column binds its emitter from this session, and without it \
             every DA delta is dropped with reason=no_emitter"
        );
    }

    #[test]
    fn seed_session_scope_from_inputs_sets_env_and_cms_state() {
        let session = AgentSessionApi::create(Some("sid"), None, SessionAgentCard::None);
        seed_session_scope_from_inputs(
            &session,
            &serde_json::json!({"query": "x", "deviceId": "demo-device-001"}),
        );
        assert_eq!(
            session
                .get_env("deviceId")
                .and_then(|v| v.as_str().map(|s| s.to_string())),
            Some("demo-device-001".to_string())
        );
        assert_eq!(
            session
                .get_state("cms.deviceId")
                .and_then(|v| v.as_str().map(|s| s.to_string())),
            Some("demo-device-001".to_string())
        );
    }

    #[tokio::test]
    async fn merge_controller_config_overlays_duplex_flags() {
        let agent = build_agent().await;
        let mut map = Map::new();
        map.insert(
            "enable_parallel_coordination".to_string(),
            Value::Bool(true),
        );
        map.insert(
            "allow_parallel_session_queries".to_string(),
            Value::Bool(false),
        );
        map.insert(
            "default_task_type".to_string(),
            Value::String("react".to_string()),
        );
        map.insert("bogus_unknown_key".to_string(), Value::Bool(true));
        let merged = agent.merge_controller_config(&map);
        assert!(merged.enable_parallel_coordination);
        assert!(!merged.allow_parallel_session_queries);
        assert_eq!(merged.default_task_type(), "react");
        // unknown key ignored (no panic).
    }

    #[tokio::test]
    async fn configure_pushes_config_to_controller() {
        let agent = build_agent().await;
        // Single strong owner (handlers hold Weak) -> try_unwrap yields the
        // owned agent for `&mut self` configure. `unwrap_or_else` (not
        // `expect`) avoids requiring `DuplexReActAgent: Debug`.
        let mut agent = Arc::try_unwrap(agent).unwrap_or_else(|_| panic!("single strong owner"));
        let config = serde_json::json!({ "enable_session_ua_atomicity": true });
        agent.configure(config).await.unwrap();
        assert_eq!(
            agent.get_config()["enable_session_ua_atomicity"],
            Value::Bool(true)
        );
    }

    #[tokio::test]
    async fn publish_background_completion_default_async_summary() {
        let agent = build_agent().await;
        // Default BackgroundCompletionPolicy -> ResultDelivery::AsyncSummary
        // (matches java DEFAULT), so the host publishes via the async-summary path.
        assert!(agent.publish_background_completion_as_async_summary());
        assert_eq!(
            agent
                .runtime_config()
                .background_completion_policy()
                .result_delivery(),
            ResultDelivery::AsyncSummary
        );
    }

    /// B5b (Phase 1a): `register_rail` stores into the agent's callback manager
    /// and `fire_callback_event` dispatches through it - the path the ReactLoop
    /// takes at `fire_before_invoke` (BEFORE_INVOKE) and
    /// `railed_call_model` (BEFORE/AFTER_MODEL_CALL).
    /// Previously `register_rail` was a no-op and the loop fired with
    /// `firer=None`, so registered rails were inert.
    #[tokio::test]
    async fn register_rail_stores_and_fire_callback_event_dispatches() {
        use crate::agent_base::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail};
        use async_trait::async_trait;
        use std::sync::{Arc, Mutex};

        struct RecordingRail {
            events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
        }
        #[async_trait]
        impl AgentRail for RecordingRail {
            async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
                self.events
                    .lock()
                    .unwrap()
                    .push(AgentCallbackEvent::BeforeInvoke);
            }
            async fn before_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
                self.events
                    .lock()
                    .unwrap()
                    .push(AgentCallbackEvent::BeforeModelCall);
            }
            async fn after_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
                self.events
                    .lock()
                    .unwrap()
                    .push(AgentCallbackEvent::AfterModelCall);
            }
        }

        let agent = build_agent().await;
        let events = Arc::new(Mutex::new(Vec::new()));
        // Single strong owner (handlers hold Weak back-refs) -> try_unwrap
        // yields the owned agent for the `&mut self` register_rail call.
        let mut agent = Arc::try_unwrap(agent).unwrap_or_else(|_| panic!("single strong owner"));
        agent
            .register_rail(Box::new(RecordingRail {
                events: events.clone(),
            }))
            .await
            .expect("register_rail ok");

        // Fire through the agent's firer (the ReactLoop's dispatch path).
        let mut ctx = AgentCallbackContext::new();
        agent
            .fire_callback_event(AgentCallbackEvent::BeforeInvoke, &mut ctx)
            .await;
        agent
            .fire_callback_event(AgentCallbackEvent::BeforeModelCall, &mut ctx)
            .await;
        agent
            .fire_callback_event(AgentCallbackEvent::AfterModelCall, &mut ctx)
            .await;

        let got = events.lock().unwrap().clone();
        assert_eq!(
            got,
            vec![
                AgentCallbackEvent::BeforeInvoke,
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::AfterModelCall,
            ]
        );
    }

    /// B5b: the duplex tool-call path extracts the host agent's callback
    /// manager as the `RailExecutor` firer (was `None` -> tool rails inert),
    /// and `ReactLoop::fire_after_invoke` dispatches `AFTER_INVOKE` with the
    /// result stamped onto `ctx.inputs`. Mirrors the production extraction in
    /// `DuplexAbilityManager::run_single_tool_call` and the `run`/
    /// `run_from_pending` finally block.
    #[tokio::test]
    async fn tool_rails_fire_via_extracted_firer_and_after_invoke_stamps_result() {
        use crate::agent_base::rail::{
            AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail, RailError,
            RailExecutor,
        };
        use async_trait::async_trait;
        use std::sync::{Arc, Mutex};

        struct RecordingRail {
            events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
        }
        #[async_trait]
        impl AgentRail for RecordingRail {
            async fn before_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
                self.events
                    .lock()
                    .unwrap()
                    .push(AgentCallbackEvent::BeforeToolCall);
            }
            async fn after_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
                self.events
                    .lock()
                    .unwrap()
                    .push(AgentCallbackEvent::AfterToolCall);
            }
            async fn after_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
                self.events
                    .lock()
                    .unwrap()
                    .push(AgentCallbackEvent::AfterInvoke);
            }
        }

        let agent = build_agent().await;
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut agent = Arc::try_unwrap(agent).unwrap_or_else(|_| panic!("single strong owner"));
        agent
            .register_rail(Box::new(RecordingRail {
                events: events.clone(),
            }))
            .await
            .expect("register_rail ok");

        // Tool-call rail dispatch: extract the firer exactly as
        // `run_single_tool_call` does (`agent_callback_manager()` off the
        // base-agent view), then run a tool body through `RailExecutor`.
        let mut ctx = AgentCallbackContext::new();
        let firer: &dyn AgentCallbackFirer = agent.agent_callback_manager();
        let _outcome = RailExecutor::execute(
            &mut ctx,
            Some(AgentCallbackEvent::BeforeToolCall),
            Some(AgentCallbackEvent::AfterToolCall),
            Some(AgentCallbackEvent::OnToolException),
            Some(firer),
            |_ctx| {
                Box::pin(async {
                    Ok::<serde_json::Value, RailError>(serde_json::json!({ "ok": true }))
                })
            },
        )
        .await
        .expect("rail execute ok");

        // AfterInvoke: `fire_after_invoke` stamps the result + dispatches.
        // Seed `ctx.inputs` as an object (production: `fire_before_invoke`
        // already populated it) so the result-stamp path is exercised.
        ctx.inputs = serde_json::json!({ "query": "demo" });
        let result = serde_json::json!({ "output": "done" });
        let override_res =
            ReactLoop::fire_after_invoke(agent.as_base_agent(), &mut ctx, Some(&result)).await;
        assert!(override_res.is_none(), "no force-finish requested");

        let got = events.lock().unwrap().clone();
        assert_eq!(
            got,
            vec![
                AgentCallbackEvent::BeforeToolCall,
                AgentCallbackEvent::AfterToolCall,
                AgentCallbackEvent::AfterInvoke,
            ]
        );
        // result stamped onto ctx.inputs for AFTER_INVOKE rails.
        assert_eq!(ctx.inputs.get("result"), Some(&result));
    }

    #[tokio::test]
    async fn ability_facade_parallel_and_resume_hint() {
        let agent = build_agent().await;
        assert!(!agent.is_parallel_tool_execution_enabled_shared());
        agent.set_parallel_tool_execution_enabled_shared(true);
        assert!(agent.is_parallel_tool_execution_enabled_shared());
        agent.set_parallel_tool_execution_enabled_shared(false);
        assert!(!agent.is_parallel_tool_execution_enabled_shared());

        // Blank template is rejected (mirrors Java IllegalArgumentException).
        assert!(agent.set_delegate_resume_hint_template_shared(" ").is_err());
        assert!(agent
            .set_delegate_resume_hint_template_shared("e {mcp_task_id}")
            .is_ok());
        let config = agent
            .duplex_ability_manager()
            .get_mcp_async_task_prompt_config();
        assert_eq!(config.delegate_resume_hint_template(), "e {mcp_task_id}");
    }

    #[tokio::test]
    async fn ability_facade_execute_tools_empty_returns_empty() {
        let agent = build_agent().await;
        let ctx = crate::agent_base::rail::AgentCallbackContext::default();
        let entries = agent.execute_tools(&ctx, &[], None, Some("test-tag")).await;
        assert!(entries.is_empty());
    }

    #[tokio::test]
    async fn register_rail_shared_folds_tools_into_ability_manager() {
        use crate::tools::tool_card::ToolCard;
        use crate::agent_base::rail::{AgentCallbackContext, AgentRail};
        use async_trait::async_trait;

        struct ToolsRail {
            cards: Vec<ToolCard>,
        }
        #[async_trait]
        impl AgentRail for ToolsRail {
            fn tools(&self) -> Vec<ToolCard> {
                self.cards.clone()
            }
        }

        let agent = build_agent().await;
        let card = ToolCard::new("card-1", "rail_tool", "rail-provided tool");
        agent
            .register_rail_shared(Box::new(ToolsRail { cards: vec![card] }))
            .await
            .expect("register_rail_shared ok");

        // The tool card reaches `list_tool_info` (the shared inbox is drained
        // there) — this was the 2c-β gap: `register_rail_shared` previously
        // registered the rail but not its tools.
        let infos = agent.get_ability_manager().list_tool_info();
        assert!(infos.iter().any(|i| i.name == "rail_tool"));
    }

    #[tokio::test]
    async fn add_matcher_and_task_executor_reach_controller() {
        use crate::controller::schema::controller_output::{
            ControllerOutputChunk, ControllerOutputPayload,
        };
        use crate::controller::task::Task;
        use crate::duplexagent::matcher::{
            AbstractTaskMatcher, MatchContext, MatchResult, TaskMatcher,
        };
        use crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;
        use crate::models::tool_call::ToolCall;
        use crate::session::agent_session::TaskScopedAgentSessionApi;
        use async_trait::async_trait;
        use std::sync::Arc;

        struct DummyMatcher {
            base: AbstractTaskMatcher,
        }
        impl TaskMatcher for DummyMatcher {
            fn get_priority(&self) -> i32 {
                self.base.priority()
            }
            fn get_matcher_id(&self) -> &str {
                self.base.matcher_id()
            }
            fn match_query(&self, _query: &str, _context: &MatchContext) -> MatchResult {
                self.base.no_match()
            }
            fn build_tool_calls(
                &self,
                _result: &MatchResult,
                _context: &MatchContext,
                _task: &Task,
            ) -> Vec<ToolCall> {
                Vec::new()
            }
        }

        struct EchoExecutor;
        #[async_trait]
        impl DuplexTaskExecutor for EchoExecutor {
            async fn execute_ability(
                &self,
                _task_id: &str,
                _session: Arc<TaskScopedAgentSessionApi>,
            ) -> Result<Vec<ControllerOutputChunk>, String> {
                Ok(vec![ControllerOutputChunk::new(
                    0,
                    ControllerOutputPayload::task_completion(vec![]),
                )
                .with_last_chunk()])
            }
        }

        let agent = build_agent().await;
        let m: Arc<dyn TaskMatcher> = Arc::new(DummyMatcher {
            base: AbstractTaskMatcher::new("dummy-matcher", 5),
        });
        agent.add_matcher(m);
        agent
            .add_task_executor("dummy-type", Arc::new(EchoExecutor))
            .await;

        // The controller's task scheduler now resolves both registrations.
        assert!(
            agent
                .controller()
                .task_scheduler()
                .executor_registry()
                .has_executor("dummy-type")
                .await
        );
        assert!(agent.controller().config().base.event_queue_size > 0);
    }

    #[tokio::test]
    async fn configure_with_config_replaces_wholesale() {
        let agent = build_agent().await;
        let mut cfg = DuplexControllerConfig::default();
        cfg.set_enable_mcp_input_resp(true);
        cfg.set_allow_parallel_session_queries(false);
        agent
            .configure_with_config(cfg)
            .await
            .expect("full replace ok");

        let snapshot = agent.get_config();
        assert_eq!(snapshot["enable_mcp_input_resp"], true);
        assert_eq!(snapshot["allow_parallel_session_queries"], false);

        // Reconfigure is idempotent (auto rails reset) and the second replace sticks.
        let mut cfg2 = DuplexControllerConfig::default();
        cfg2.set_enable_mcp_input_resp(false);
        agent
            .configure_with_config(cfg2)
            .await
            .expect("2nd replace ok");
        assert_eq!(agent.get_config()["enable_mcp_input_resp"], false);
    }
}
