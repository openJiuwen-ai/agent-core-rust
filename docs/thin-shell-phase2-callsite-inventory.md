# Thin-shell Phase 2 — `getDuplexController` / `ReactLoop` call-site inventory

Purpose: decide the **minimum JNI proxy surface** before Phase 3 can stop constructing the Java `DuplexController` / `ReactLoop` engine.

Related Phase 1 observability: log tag `[duplex-runtime]` (`runtime=rust` | `runtime=java-legacy`).

---

## Status (2026-08-03)

**Phase 0–4 + Phase 6a–6c largely done.**

| Item | Status |
|------|--------|
| Observability `[duplex-runtime]` | ✅ |
| `DuplexControllerApiProxy` (rust JNI publish only) | ✅ |
| Hollow ctor / no Java EQ | ✅ **Java EQ/scheduler deleted** |
| Matcher / task-executor dual-write | ✅ |
| `executeTools` JNI + Bridging AM | ✅ |
| `ReactLoop` stub (TLS + `SystemReactLoop` hooks) | ✅ |
| Delete `scheduler/` orchestration + `matcher/coordinator/` + `ReActTaskExecutor` | ✅ |
| `JniDuplexTaskExecutorAdapter` moved to `matcher/` | ✅ |
| Delete `async/` impl + `ua/` | ❌ deferred (demo/rails still reference) |
| BBP multi-service smoke | ❌ pending install + live services |
| Slim `DuplexReActAgent` to ~200–400 lines | ⏳ partial (orchestration removed; file still large) |

### Deleted this cut
- `scheduler/DuplexTaskScheduler.java`, `ParallelEventQueue.java`, `RoutingEventHandler.java`
- `react/ReActTaskExecutor.java`
- entire `matcher/coordinator/`

### Remaining (do not blind-delete)
- `async/{tool,runner,client,rails,progress,input}` — `DuplexAbilityManager` MCP wrap + demo `McpAsyncTaskResultSink`
- `ua/` — still used by hollow `DuplexController` / rails / placeholder helpers
- Demo-facing types listed in plan §A/B (keep)

### Local gate
- `mvn -DskipTests compile` ✅
- Adapter/hydrate unit tests ✅
- `SystemAgentMatcherSpikeTest` (weather / car-control / chat / executeTools) ✅

### Next
1. BBP `./build.sh --install` + multi-agent smoke; grep for accidental `java-legacy`
2. Phase 6e/6f: stub or JNI-only MCP async ops → delete `async/` impl; shrink `ua/`
3. Further slim `DuplexReActAgent` / optional hollow-delete of unused `DuplexController` methods
