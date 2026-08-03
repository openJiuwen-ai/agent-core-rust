# Thin-shell Phase 2 — `getDuplexController` / `ReactLoop` call-site inventory

Purpose: decide the **minimum JNI proxy surface** before Phase 3 can stop constructing the Java `DuplexController` / `ReactLoop` engine.

Related Phase 1 observability: log tag `[duplex-runtime]` (`runtime=rust` | `runtime=java-legacy`).

---

## 1. `getDuplexController()` — who calls it?

**Demo (`openjiuwen_demo`): zero call sites.** Rails do not touch the controller API.

### Framework (`openjiuwen-jni` Java)

| Caller | Uses controller for | Methods on `DuplexControllerApi` |
|--------|---------------------|----------------------------------|
| `RemoteAgentDelegationRail.resolveControllerConfig` | Feature gate | **`getConfig()` only** → `BackgroundDelegationEventPublisher.isEnabled(config)` → `DuplexControllerConfigSupport.isBackgroundCompletionEventEnabled` |
| `InFlightLocalToolInterruptRail.resolveControllerConfig` | Same feature gate | **`getConfig()` only** |
| `BackgroundDelegationEventPublisher.resolveDuplexController` | Publish U* / bg complete | **`publishBackgroundDelegationComplete(...)`** (+ optional formatter overload) |
| `RemoteDelegationProgressEventPublisher.resolveDuplexController` | Publish progress | **`publishRemoteDelegationProgress(...)`** |
| `DuplexAbilityManager.assembleToolKwargs` | MCP async kwargs | **`DuplexReActAgent`:** host agent + duplex API (no `getController()`). **Other duplex hosts:** duplex API + controller when API is concrete `Controller`. |

### `DuplexControllerApi` full surface (today)

```text
getConfig()
publishBackgroundDelegationComplete(session, payload)
publishBackgroundDelegationComplete(session, payload, queryFormatter)
publishRemoteDelegationProgress(session, payload)
publishMcpAsyncTaskProgress(session, payload)
```

### Config flags actually read via `getConfig()` on this path

From `DuplexControllerConfigSupport` usage tied to the rails above:

| Flag helper | Needed for rails? |
|-------------|-------------------|
| `isBackgroundCompletionEventEnabled` | **Yes** (delegation rails gate) |
| `isSessionUaAtomicityEnabled` | Used by Java controller/UA wiring, not by demo rails via getDuplexController |
| `isParallelSessionQueriesEnabled` / coordination / matcher dispatch | Java scheduler path |
| `isInFlightDelegationPlaceholderEnabled` | Java controller / placeholder path |

**JNI proxy minimum for Phase 2 (rails-only):**

1. `getConfigJson()` or keep returning a **hydrated `DuplexControllerConfig` POJO** from rust configure blob (read-only is enough for rails).
2. `publishBackgroundDelegationComplete` → rust publisher.
3. `publishRemoteDelegationProgress` → rust publisher.
4. `publishMcpAsyncTaskProgress` → rust publisher.
5. **✅ Softened:** MCP async prefers `MCP_ASYNC_TASK_HOST_AGENT_KWARG` → `agent.stream` (rust JNI) for LLM rounds; progress uses `MCP_ASYNC_TASK_DUPLEX_API_KWARG` / proxy. Legacy `Controller` kwargs remain for non-duplex hosts.

---

## 2. `ReactLoop` — who depends on the Java class?

### Demo

| Site | Kind | Phase impact |
|------|------|----------------|
| External subclass of `ReactLoop` (if any) | Subclass hook via `createReactLoop` | Keep class + protected hooks; **2026-08 audit:** demo 8 agents do **not** override `createReactLoop` (inventory’s `SystemReactLoop` line is speculative / stale) |
| `SystemAgentAbilityManager` | `ReactLoop.isBackgroundCompletionRound()` | Static TLS; rust path binds via JNI → `ReactRoundContext` |
| `SurfaceNotifySaMsgOutputRail` | `ReactLoop.isBackgroundCompletionRound()` | Same |
| Tests binding `ReactLoop.bindBackgroundCompletionRound` | Test harness | Keep static API |

Many demo rails only **mention** ReactLoop in javadoc (force-finish / TA commit semantics) — no compile dependency.

### Framework (shell stays; engine = java-legacy only)

| Cluster | Role |
|---------|------|
| `DuplexReActAgent` field + `createReactLoop` / `getReactLoop` | Type + subclass hook; **Model lazy** (Phase-3c) |
| `ReActTaskExecutor` | Binds TLS then `run`/`runFromPending` — **only after** `ensureJavaOrchestrationReady` |
| `RoutingEventHandler` | Holds `ReactLoop`; `invokePlanModelOnly` — same |
| `DuplexController.wireUaAtomicity(ReactLoop)` | UA wiring when orchestration ready |
| `BackgroundHistoryRail`, `McpInputRespRail`, `McpAsyncTaskProgressSupport`, `AbandonedCallHistoryFilterRail` | Static TLS helpers on `ReactLoop` |

**Important:** On the **rust happy path**, Java `ReactLoop.run` is not the invoke engine. TLS for rails is bound by rust rail dispatch (`JniDuplexReActAgent.applyRoundContext` → `ReactRoundContext`), so `ReactLoop.isBackgroundCompletionRound()` still works.

---

## 3. `getController()` (concrete `DuplexController` / `Controller`)

| Site | Need |
|------|------|
| `DuplexReActAgent.getController()` | Public API; matchers / legacy |
| `InFlightLocalToolInterruptRail` / `RemoteAgentDelegationRail` | Fallback when agent is `ControllerAgent` not `DuplexHostAgent` |
| `DuplexAbilityManager` | MCP async kwargs (`instanceof Controller`) |
| Publishers | Fallback via `ControllerAgent.getController()` |

Demo does **not** call `getController()` directly.

---

## 4. Recommended Phase 2 → Phase 3 cut order

1. **✅ Done (Phase-2 seam):** `DuplexControllerApiProxy` — `getDuplexController()` returns the proxy;
   `getConfig()` from Java configure snapshot.
2. **✅ Done (MCP soft-decouple + Phase-3b):** `DuplexReActAgent` kwargs use host agent +
   duplex API (no `getController()`). LLM rounds call `agent.stream` → rust; progress
   publishes via duplex API / proxy. Legacy hosts may still put a concrete `Controller`.
3. **✅ Done (JNI publish*):** proxy prefers rust JNI publish → rust DuplexController EQ;
   Java controller is fallback only.
4. **✅ Done (TLS parity):** duplex `dispatchCallback` receives rust round-context JSON and
   binds Java `ReactRoundContext` (background_completion / task_id / progress / mcp_progress)
   before rail `accept`, so demo `ReactLoop.isBackgroundCompletionRound()` works on rust path.
5. **✅ Done (Phase-3 hollow ctor, deferred init):** when rust is live, skip Java
   TaskScheduler/EQ/RoutingEH at construction; {@code ensureJavaOrchestrationReady()}
   runs on legacy invoke/stream, {@code getController()}, or Java publish fallback.
6. **✅ Done (Phase-3b):** MCP async LLM rounds via {@code hostAgent.stream} so
   duplex path does not force {@code getController()} / Java EQ; Path A/B Json
   templates fold into the inputs map ({@code mcp_input_template}).
7. **✅ Done (Phase-3c hollow ReactLoop):** keep class + static TLS + subclass hooks;
   lazy Java {@code Model}; {@code run}/{@code runFromPending}/{@code invokePlanModelOnly}
   remain for java-legacy only and log {@code [duplex-runtime] runtime=java-legacy}.
   Do **not** no-op {@code run} while the legacy escape hatch exists.
8. **✅ Done (Phase-3d matcher bridge):**
   - Ctor now calls no-arg {@code configureMatchers()} (SystemAgent override was previously skipped).
   - {@code getController()} no longer forces Java EQ when rust is live (hollow controller).
   - {@code addMatcher}/{@code addTaskExecutor} dual-write to rust via
     {@code JniTaskMatcher} / {@code JniDuplexTaskExecutor}.
9. **✅ Gate check (local):** `cargo check -p openjiuwen-core -p openjiuwen-jni`;
   core matcher tests 72 pass; `mvn -DskipTests compile`;
   `JniTaskMatcherAdapterTest` + rust `jni_callback_matcher` unit tests pass.
10. **Next:** BBP live smoke (weather QA / car-control + near-zero
    {@code runtime=java-legacy}); then delete deferred Java orchestration packages.

---

## 5. Non-goals for Phase 2

- Do not delete `scheduler/`, `ReactLoop.java`, or built-in delegation rails yet.
- Do not require demo PR yet (`SystemReactLoop` stays).
- Do not remove java-legacy fallback until Phase 1 logs show zero `runtime=java-legacy` in BBP smoke.
