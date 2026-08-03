# Thin-shell Phase 2 — call-site inventory / status

Related observability: `[duplex-runtime]` (`runtime=rust`).

## Status (2026-08-03, post MCP cancel JNI)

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
| BBP multi-service compile gate | ✅ system/media/carcontrol/navi |
| BBP multi-service live smoke | ❌ pending (needs running stack) |

### Local / BBP gates
- `cargo build -p openjiuwen-jni` + sync `.so` → `target/debug`
- `mvn install` + adapter/hydrate/cancel unit tests
- BBP `-pl system_agent_service,media-agent-service,carcontrol-agent-service,navi-agent-service -am compile`

### Remaining optional
- Live smoke: SA ↔ media/navi/carcontrol async-cancel path
- Further DuplexReActAgent slim (config merge / stream helpers)
- Delete `RemoteA2aStreamBridge` only after confirming zero `java_legacy` A2A hits
