# ReActControllerAgent sink + ControllerOutputConverter (core-rust-sink Phase 8, step 6)

## Goal
Port Java `duplexagent/ReActControllerAgent.java` (316 lines) + its invoke
dependency `controller/schema/ControllerOutputConverter.java` (184 lines) to rust
`openjiuwen-core`. This makes the sunk `DuplexAbilityManager` + `ReactLoop` +
`DuplexController` **live** behind a real host agent (the keystone consumer of
B-2). Deps all sunk (DuplexAbilityManager 9486768, ReactLoop, DuplexController,
RoutingEventHandler, ReActTaskExecutor, ContextEngine, ReactRuntimeConfig,
BackgroundCompletionPolicy, InFlightDelegationKeys, Runner::release).

Per standing rule: sink ONLY java existing capabilities; faithful port; 4-gate
(cargo 0 err → core tests 0 fail → jni `mvn clean install -DskipTests` → BBP
`mvn clean install -DskipTests`, gate3 before gate4); commit on main; commit
msg ends `Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>`.

## KEY DESIGN DECISION: Weak owner back-ref (cycle break)

Java ctor wires `this` as the host into `ReActTaskExecutor` + `RoutingEventHandler`
(GC'd cycle). Rust `Arc` cycles leak AND a strong self-referential
`Arc<dyn DuplexHostAgent>` makes the agent multi-owner → `Arc::get_mut` fails →
`BaseAgent::invoke(&mut self)` / `configure(&mut self)` become **uncallable**.

`DuplexHostAgent` returns `&`-refs (`get_ability_manager -> &dyn AbilityManager`,
`get_card -> &AgentCard`, …), so the host **cannot** live behind a `Mutex`
(lifetime). Therefore the agent is a plain `Arc<Self>` and the back-ref must be
**`Weak<dyn DuplexHostAgent>`** — the correct rust idiom for java's GC'd `this`
back-ref. Result: the agent's `Arc` has a single strong owner (the caller) →
`Arc::get_mut` works in tests → invoke/configure are testable; no leak.

**Minimal refactor of sunk handlers** (ctor signatures UNCHANGED so the 2 existing
test call-sites + ReactPlanInvoker are untouched):
- `ReActTaskExecutor`: field `owner_agent: Arc<dyn DuplexHostAgent>` → `Weak<…>`;
  `new` param stays `Arc<…>` (store `Arc::downgrade`); line ~151 clones the Weak,
  closure upgrades once at top with early-`return Err` if `None` → uses at 203-221
  stay byte-identical (`owner_agent: Arc<…>`).
- `RoutingEventHandler`: field → `Weak<…>`; `new` param stays `Arc<…>` (downgrade);
  ~3 use-sites upgrade first (early-return `None`/default if dropped). `ReactPlanInvoker`
  (short-lived, per-coordination) KEEPS strong `Arc` — upgraded by the builder method
  before constructing it, so ReactPlanInvoker + its use at 547 are unchanged.

This is a correctness fix to sunk placeholder code (it used strong `Arc` because no
real agent existed yet — only `StubHost` in tests), NOT new forward infra.

## Files

### New
1. `controller/schema/controller_output_converter.rs` + register in
   `controller/schema/mod.rs` (`pub mod controller_output_converter;`).
2. `duplexagent/react_controller_agent.rs` + register in `duplexagent/mod.rs`
   (`pub mod react_controller_agent;` + `pub use …::ReActControllerAgent;`).

### Edited (small)
3. `controller/schema/event.rs`: add `InputEvent::from_user_input(value: Value)
   -> InputEvent` (java `fromUserInput`: String→text frame, Map→json frame, else
   err). Faithful port of a live java static.
4. `duplexagent/react/react_task_executor.rs`: Weak back-ref (above).
5. `duplexagent/scheduler/routing_event_handler.rs`: Weak back-ref (above).
6. `duplexagent/duplex_ability_manager.rs`: add `pub fn base_mut(&mut self) ->
   &mut BaseAbilityManager` (Chunk C only added `base()`; needed for
   `BaseAgent::ability_manager_mut`).

## Part 1 — ControllerOutputConverter (faithful port, rust OutputData model)

`pub fn to_invoke_result(output: &ControllerOutput) -> Value` + private helpers.
Java's `output.getData()` is a heterogeneous `List<Object>` (chunks OR
`OutputSchema`); rust `OutputData` is typed `Chunks(Vec<ControllerOutputChunk>) |
Map(Map)`, and streamed `OutputSchema` (llm_output) is consumed by the stream
consumer separately (NOT in `ControllerOutput.data`). So the
`OutputSchema`-list branches (extractInteractionSchemas / extractAnswerFromOutputSchemas /
aggregateLlmOutputContent) are **java-only / inexpressible** in rust's typed model
(streamed llm_output never lands in ControllerOutput.data) — documented divergence,
not a capability drop. Port the expressible paths:
- `OutputData::Map(m)` → `normalize_invoke_map(m)` (ensure `result_type`, default
  `"answer"`) → `Value::Object`.
- `OutputData::Chunks(chunks)` → iterate, first chunk whose `payload.type_ ==
  "task_completion"` → `extract_answer_from_payload` (DataFrame::Json with
  `output`/`result_type` → normalize; DataFrame::Text non-blank →
  `{output, result_type:"answer"}`); else `empty_answer()` `{output:"",
  result_type:"answer"}`.
- `null` output → `empty_answer()`.
Helpers: `normalize_invoke_map`, `extract_answer_from_payload`, `empty_answer`.
(Drop `fill_output_from_llm_output_chunks`/`aggregateLlmOutputContent` — no
llm_output in rust ControllerOutput; documented.)

## Part 2 — ReActControllerAgent

### Struct (mirrors java fields)
```rust
pub struct ReActControllerAgent {
    card: AgentCard,
    duplex_ability_manager: DuplexAbilityManager,   // real registry (owned)
    config: DuplexControllerConfig,                 // snapshot (configure mutates)
    controller: Arc<DuplexController>,
    runtime_config: ReactRuntimeConfig,
    react_loop: Arc<ReactLoop>,
}
```
- `context_engine`: NOT a field — java owns it but rust `DuplexController::new`
  takes `ContextEngine` by value + wraps `Arc<Mutex<>>`; agent exposes it via
  `controller.context_engine()` (shared Arc). `getContextEngine()` →
  `Arc::clone(self.controller.context_engine())`.
- Controller's `ability_manager`: `DuplexController::new` takes `BaseAbilityManager`
  by value but the controller ONLY exposes it (line 592), never uses it for
  routing/execution (executor gets ability from the host). So pass a placeholder
  `BaseAbilityManager::new()`; the real registry is the agent's
  `duplex_ability_manager` (used by executor via `get_ability_manager`). Documented.

### Two-phase ctor (self-referential back-ref needs `Arc<Self>`)
```rust
async fn build(card, runtime_config, ctx_cfg: Option<ContextEngineConfig>)
    -> Result<Self, BaseError>            // no handlers wired (no Arc yet)
pub async fn new(card, runtime_config, ctx_cfg) -> Result<Arc<Self>, BaseError> {
    let arc = Arc::new(Self::build(...).await?);
    arc.init().await?;                     // wires handlers with Arc::clone back-ref
    Ok(arc)
}
async fn init(self: &Arc<Self>) -> Result<(), BaseError> {
    let owner: Arc<dyn DuplexHostAgent> = Arc::clone(self) as _;
    // ReActTaskExecutor (deps from controller accessors; ability_manager discarded)
    let deps = TaskExecutorDependencies { config: self.controller.config().base.clone(),
        ability_manager: Arc::clone(self.controller.ability_manager()),
        context_engine: Arc::clone(self.controller.context_engine()),
        task_manager: self.controller.task_manager(),
        event_queue: <see below> };
    let exec = Arc::new(ReActTaskExecutor::new(deps, Arc::clone(&self.react_loop), Arc::clone(&owner)));
    self.controller.add_task_executor(ReActTaskExecutor::TASK_TYPE, exec).await;
    // RoutingEventHandler (set_event_handler auto-sets matcher registry + share_config)
    let handler = RoutingEventHandler::new(Arc::clone(&self.react_loop), Arc::clone(&owner),
        self.controller.config_arc(), Arc::clone(self.controller.context_engine()),
        self.controller.task_manager(), self.controller.task_scheduler());
    self.controller.set_event_handler(Arc::new(handler)).await;
    self.controller.wire_ua_atomicity(Some(self.react_loop.as_ref())).await;
    Ok(())
}
```
- `TaskExecutorDependencies.event_queue: Arc<EventQueue>` — `ReActTaskExecutor::new`
  discards it (stores only task_manager + context_engine). Construct a minimal
  `Arc::new(EventQueue::new(config.base.clone()))` placeholder (faithful: java deps
  carry it; rust executor ignores it). *(Verify EventQueue::new signature during impl.)*
- `ReactLoop::new` returns `Result<Self,String>` → `?` + map err to BaseError.
- `apply_shared_buffer_lock_flag()` → **documented no-op** (rust uses `Arc<Mutex>`,
  no java `SessionSharedBufferLock` flag; `DuplexControllerConfigSupport.
  isSessionSharedBufferLockEnabled` has no rust equivalent — rust concurrency model
  doesn't need it). Called from build/configure for parity, body empty + comment.

### impl BaseAgent
- `card()` → `&self.card`
- `ability_manager()` → `self.duplex_ability_manager.base()` (`&BaseAbilityManager`)
- `ability_manager_mut()` → `self.duplex_ability_manager.base_mut()`
- `prompt_builder()` / `prompt_builder_mut()` → panic-stub (ControllerAgent precedent;
  duplex uses no SystemPromptBuilder)
- `register_rail(_)` → `Ok(())` no-op (ControllerAgent precedent)
- `invoke(&mut self, inputs, session)` → if `session.is_none()` Err(AGENT_CONTROLLER_RUNTIME_ERROR,
  "session is required"); else `Ok(to_invoke_result(&self.invoke_controller(inputs, session.unwrap())?))`
- `stream(self: Box<Self>, ..)` → **STUB** `Box::pin(futures::stream::empty())` + comment
  "callers use controller().stream() / inherent stream()" (ControllerAgent precedent;
  real duplex streaming is the inherent method, signature differs from the trait)
- `configure(&mut self, config: Value)` → if Object: `self.config = self.merge_controller_config(&config)`;
  `self.controller.set_config(self.config.clone()).await`; (apply_shared_buffer_lock_flag no-op);
  `self.controller.wire_ua_atomicity(Some(self.react_loop.as_ref())).await`; `Ok(())`.
  (Java's `instanceof ControllerConfig` full-replace branch is java-only — rust
  callers go through Value map-merge; documented.)
- `get_config()` → `serde_json::to_value(&self.config)`

### impl DuplexHostAgent (all `&self`)
- `get_duplex_controller()` → `Some(&self.controller as &dyn DuplexControllerApi)`
- `get_ability_manager()` → `&self.duplex_ability_manager` (`&dyn AbilityManager`)
- `get_card()` → `&self.card`
- `get_in_flight_placeholder_formatter()` → runtime_config formatter or `DefaultInFlightPlaceholderFormatter`
- `publish_background_completion_as_async_summary()` → policy logic
  (BackgroundCompletionPolicy::default result_delivery or runtime_config override == AsyncSummary)
- `as_agent_ref()` → `Some(self)` (override default None)

### impl AgentRef (cross-downcasts, override defaults)
- `as_duplex_host_agent()` → `Some(self)`
- `as_base_agent()` → `Some(self)`

### Inherent methods / helpers
- `controller() -> &Arc<DuplexController>`
- `react_loop() -> &Arc<ReactLoop>`; `runtime_config() -> &ReactRuntimeConfig`;
  `context_engine() -> Arc<Mutex<ContextEngine>>` (delegates to controller)
- `release_session(&self, session_id: &str)` (async) →
  `self.controller.event_queue().unsubscribe(self.card.id(), session_id).await` +
  `Runner::release(session_id).await`
- `invoke_controller(&self, inputs: Value, session: Session) -> Result<ControllerOutput>` →
  `InputEvent::from_user_input(inputs)` + `self.to_agent_session(&session)` +
  `self.controller.clone().invoke(input_event, agent_session).await`
- `stream(self: &Arc<Self>, inputs: Value, session: Arc<CockpitAgentSessionApi>,
  stream_modes: Option<Vec<StreamMode>>) -> Result<ParallelControllerStream>` →
  `InputEvent::from_user_input` + deferred-a2a-task-id metadata (if inputs Object has
  `InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID`, stamp onto
  input_event.metadata) + `self.controller.clone().stream(input_event, session, stream_modes)`
  (real duplex streaming path; jni step-7 uses this)
- `to_agent_session(&self, session: &Session) -> Arc<CockpitAgentSessionApi>` →
  `CockpitAgentSessionApi::from_inner(Arc::new(AgentSessionApi::new(
  Some(session.session_id()), None, self.card.clone())))` (java `toAgentSession`
  instanceof branches don't apply — rust `Session` is the base type, never an
  `AgentSessionApi`; this is the java fallback `TaskScopedAgentSessionApi.create(sid,null,card)`)
- `merge_controller_config(&self, map: &Value) -> DuplexControllerConfig` → start from
  `self.config.clone()`, for each known field present in the Object map call the
  matching setter on a `DuplexControllerConfig` (replaces java `Introspector` reflection
  with explicit field dispatch: base ControllerConfig fields via `self.config.base.set_*`
  + duplex fields via `set_enable_parallel_coordination` etc.); unknown keys logged+ignored
  (java warning). *(Field list: maxConcurrentTasks, scheduleInterval, taskTimeout,
  defaultTaskPriority, enableTaskPersistence, eventQueueSize, eventTimeout,
  enableIntentRecognition, intentLlmId, intentConfidenceThreshold, intentTypeList,
  defaultTaskType, enableParallelCoordination, enableImmediateMatcherToolDispatch,
  allowParallelSessionQueries, enableSessionUaAtomicity, enableInFlightDelegationPlaceholder,
  enableBackgroundCompletionEvent — map to existing setters.)*

## Tests (core, gate 2)
- `controller_output_converter`: map path, chunks→task_completion Json/text answer,
  no-completion→empty_answer, null→empty_answer, result_type default.
- `to_agent_session`: Session → CockpitAgentSessionApi with matching session_id.
- `merge_controller_config`: base + duplex field merge from Value; unknown key ignored;
  default result_type preserved.
- `ReActControllerAgent::new` constructs without panic (controller + react_loop wired,
  executor registered, event handler set) — build a minimal agent, assert
  `controller().task_scheduler().get_task_executor_registry().has_executor("react")`.
- DuplexHostAgent `&self` surface: `get_card`, `get_ability_manager` returns the
  `DuplexAbilityManager`, `get_duplex_controller` Some, `as_agent_ref`/`as_base_agent`/
  `as_duplex_host_agent` Some.
- `invoke` E2E (single strong owner → `Arc::get_mut`): register an echo tool/ability,
  build session, assert `invoke` returns `{output, result_type:"answer"}` via converter.
  *(If full react-loop E2E is too heavy, assert invoke wires InputEvent + reaches
  controller.invoke and the converter shapes output — cover the new glue.)*
- Weak back-ref: after `new`, `Arc::strong_count == 1` (handlers hold Weak); dropping
  the agent makes handler Weak upgrade return None (no leak).
- Sunk handler/executor tests still pass (regression guard for the Weak refactor).

## 4-gate + commit
1. `cargo build -p openjiuwen-core` (0 errors) + `cargo test -p openjiuwen-core` (0 fail).
2. `mvn clean install -DskipTests` at `crates/openjiuwen-jni`.
3. `mvn clean install -DskipTests` at `~/code/Jiuwen-BBP`.
4. Commit on `main`: `feat(duplexagent): sink ReActControllerAgent + ControllerOutputConverter (core-rust-sink)` + Co-Authored-By trailer.

## Deferrals (documented in code comments + memory)
- jni wiring of rust ReActControllerAgent (step 7) — container/&mut-dispatch for the
  registry (Arc<Mutex> vs Arc<Self>+get_mut) decided there; this chunk makes the rust
  component correct + testable via `Arc::get_mut`.
- `applySharedBufferLockFlag` no-op (rust Arc<Mutex> concurrency model).
- java `Introspector` reflection → explicit Value field dispatch (faithful equivalent).
- ControllerOutputConverter OutputSchema-list branches (java-only; rust typed model).
- END GOAL remaining (after this): controller/session kwargs wiring (task-mode),
  a2a streaming branch (deferred-a2a settle), delete java
  `RustTaskMcpClient`/`McpTaskClientRegistrar.MCP_TOOL_WRAPPER`, McpInputRespRail.
