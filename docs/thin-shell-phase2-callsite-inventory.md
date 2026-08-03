# Thin-shell Phase 2 — call-site inventory / status

Related observability: `[duplex-runtime]` (`runtime=rust`).

## Status (2026-08-03, post agent slim)

| Item | Status |
|------|--------|
| Java EQ / scheduler / coordinator deleted | ✅ |
| ReactLoop stub (TLS + SystemReactLoop hooks) | ✅ |
| executeTools JNI + Bridging AM | ✅ |
| `async/api` kept; `tool/runner/client/rails/progress/input` deleted | ✅ |
| `ua/` retained (docs + java-legacy callers) | ✅ keep stubs |
| Slim DuplexReActAgent (extract hydrator + Bridging AM) | ✅ ~1368 → ~935 |
| BBP multi-service live smoke | ❌ pending |

### Local / BBP gates
- `mvn -DskipTests compile` + adapter/hydrate/spike tests
- BBP `system_agent_service` (+ media) compile against installed jar

### Remaining optional cleanup
- Delete `RemoteA2aStreamBridge` after confirming zero java-legacy ability A2A hits
- JNI for `McpAsyncTaskOperations.cancelTask` (currently stub → false)
- Further DuplexReActAgent slim (config merge / stream helpers)
