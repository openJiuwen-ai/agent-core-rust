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
| `McpAsyncTaskOperations.cancel/refresh` → rust JNI | ✅ |
| `RemoteA2aStreamBridge` | ✅ keep (java-legacy A2A tool column only) |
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
- Only `qa_weather` JNI `addMatcher` logged at boot — local `car_control` matcher may not dual-write (车窗走 LLM→carcontrol-agent A2A)
- CarControl A2A still often >45s → E2E yaml timeouts

### Remaining optional
- Dual-write remaining SystemAgent matchers (car_control, …)
- Further DuplexReActAgent slim
- Delete `RemoteA2aStreamBridge` only after zero `java_legacy` A2A hits
