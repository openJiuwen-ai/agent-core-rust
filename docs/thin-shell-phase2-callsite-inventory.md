# Thin-shell Phase 2 — call-site inventory / status

Related observability: `[duplex-runtime]` (`runtime=rust`).

## Status (2026-08-03, post live smoke)

| Item | Status |
|------|--------|
| Java EQ / scheduler / coordinator deleted | ✅ |
| ReactLoop stub (TLS + SystemReactLoop hooks) | ✅ |
| executeTools JNI + Bridging AM | ✅ |
| `async/api` kept; Java async impl deleted | ✅ |
| `ua/` retained (java-legacy callers) | ✅ |
| Slim DuplexReActAgent (hydrator + Bridging AM extract) | ✅ ~935 |
| Extract `DuplexStreamSupport` (streamCb + parse) | ✅ agent ~807 |
| Gate then **delete** `RemoteA2aStreamBridge` | ✅ zero java_legacy A2A hits (BBP logs + default off) |
| `McpAsyncTaskOperations.cancel/refresh` → rust JNI | ✅ |
| BBP multi-service live smoke | ✅ ran (see below) |

### Live smoke (2026-08-03, stack restarted on new jar)

Stack: `./stop.sh` → `./start.sh` (system/media/navi/carcontrol/mcp/... all health 200).

Manual:
- `/api/chat` weather matcher → preset reply ✅
- `/api/chat/async-cancel/no-such-task` → JNI `mcp_async_cancel_task` logged, `cancelled=false` ✅
- `/api/chat/stream/events` weather → status/message/done ✅

`python execute.py -t smoke --timeout 120` → **14/24 PASS (58.3%)**

| Group | Result | Notes |
|-------|--------|-------|
| MCP-SMK-001/002/003/006 | PASS | tools/list, sync call, async create, **tasks/cancel** |
| MCP-SMK-004/005/007 | FAIL | poll timing / input_required / screensnap settle (mock timing) |
| A2A-SMK-004/005 | PASS | stream send + agent card |
| A2A-SMK-001/002/003/006/007 | FAIL | sync message/send checks (slow / assert shape) |
| E2E-0144/0145 | PASS | cross-domain + tool events |
| E2E-0097 | PASS | 6/6 dataset rows |
| E2E-0038/0039 | FAIL | body has `tool_name=carcontrol-agent` + 空调文案; fail is timing/`max_time_ms` (same as b2 handoff) |

### Known gaps observed in smoke
- Demo `application.properties` sets `demo.remote.carcontrol-agent-enabled=true`, so
  `SystemAgent` passes `enableCarControlMatcher=false` (`!carControlAgentEnabled`).
  Only `qa_weather` is registered by design; 车窗/空调走 LLM→`carcontrol-agent` A2A.
- Latent bug fixed: `enableCarControlMatcher` is assigned **after** `super()`, so ctor-time
  `configureMatchers()` never saw the flag. `DuplexReActAgent.configure()` now re-runs
  matcher registration (registry replace-by-id) so local `car_control` dual-writes when
  `carcontrol-agent-enabled=false`.
- CarControl A2A still often >45s → E2E yaml timeouts
- **`RemoteA2aStreamBridge` deleted (2026-08-03):** sole Java call-site was
  `DuplexAbilityManager.executeSingleToolCallWithA2a`, gated behind
  `openjiuwen.duplex.java_legacy` / `OPENJIUWEN_DUPLEX_JAVA_LEGACY` (default off when
  rust-live). BBP logs show only `runtime=rust … java_orchestration=removed`; zero
  `remote_a2a_stream_bridge` / java_legacy env hits. Tool-column streaming lives in
  rust `remote_tool_column_bridge`.

### Remaining optional
- Further DuplexReActAgent slim (config merge / matcher wiring)
- Triage MCP-004/005/007 + A2A sync smoke asserts (timing / shape)
