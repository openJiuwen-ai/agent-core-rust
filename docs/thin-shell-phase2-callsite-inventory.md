# Thin-shell Phase 2 — call-site inventory / status

Related observability: `[duplex-runtime]` (`runtime=rust`).

## Status (2026-08-03, post-bridge-delete smoke)

| Item | Status |
|------|--------|
| Java EQ / scheduler / coordinator deleted | ✅ |
| ReactLoop stub (TLS + SystemReactLoop hooks) | ✅ |
| executeTools JNI + Bridging AM | ✅ |
| `async/api` kept; Java async impl deleted | ✅ |
| `ua/` retained (java-legacy callers) | ✅ |
| Slim DuplexReActAgent (hydrator + Bridging AM extract) | ✅ ~935 |
| Extract `DuplexStreamSupport` (streamCb + parse) | ✅ agent ~807 |
| Gate then **delete** `RemoteA2aStreamBridge` | ✅ zero java_legacy A2A hits |
| `McpAsyncTaskOperations.cancel/refresh` → rust JNI | ✅ |
| BBP live smoke (pre-delete bridge) | ✅ 14/24 (58.3%) |
| BBP live smoke **after bridge delete** | ✅ **17/24 (70.8%)** |

### Live smoke (2026-08-03 ~23:02, post `RemoteA2aStreamBridge` delete)

Prep: `mvn clean install -DskipTests` (agent-core-rust; bridge class absent) →
`./stop.sh` → `./start.sh` (all health 200). Manual: weather matcher ✅;
async-cancel `cancelled=false` ✅. Logs: `runtime=rust … java_orchestration=removed`;
**zero** `remote_a2a_stream_bridge` / `runtime=java-legacy`.

`python execute.py -t smoke --timeout 120` → **17/24 PASS (70.8%)**
(report: `/tmp/report_smoke_post_bridge.json`)

| Group | Result | Notes |
|-------|--------|-------|
| MCP-SMK-001/002/003/006 | PASS | tools/list, sync, async create, **tasks/cancel** |
| MCP-SMK-004/005/007 | FAIL | poll timing / input_required / screensnap (same class) |
| A2A-SMK-001/002/004/005/006 | PASS | sync send/get + stream + card + navi (**↑ vs 14/24**) |
| A2A-SMK-003/007 | FAIL | tasks/cancel assert; carcontrol sync assert |
| E2E-0144/0145 | PASS | cross-domain + tool events |
| E2E-0097 | PASS | 6/6 dataset rows |
| E2E-0038/0039 | FAIL | carcontrol timing/`max_time_ms` |

### Known gaps
- Demo `carcontrol-agent-enabled=true` → only `qa_weather` matcher by design; HVAC via A2A.
- `configure()` re-registers matchers after subclass fields (local car_control dual-write when remote off).
- CarControl A2A often >45s → E2E yaml timeouts (BBP; don't change without approval).
- Bridge delete: no regression (14/24 → 17/24). Java class delete needs `mvn clean install`
  (plain `install` left stale `.class` in jar once).

### Remaining optional
- Further DuplexReActAgent slim (config merge / matcher wiring)
- Triage MCP-004/005/007 + A2A-003/007 smoke asserts (timing / shape)
