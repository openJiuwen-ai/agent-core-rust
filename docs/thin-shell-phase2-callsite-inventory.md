# Thin-shell Phase 2 — call-site inventory / status

Related observability: `[duplex-runtime]` (`runtime=rust`).

## Status (2026-08-03, post async cut)

| Item | Status |
|------|--------|
| Java EQ / scheduler / coordinator deleted | ✅ |
| ReactLoop stub (TLS + SystemReactLoop hooks) | ✅ |
| executeTools JNI + Bridging AM | ✅ |
| `async/api` kept; `tool/runner/client/rails/progress/input` deleted | ✅ |
| `ua/` retained (hollow controller / helpers) | ✅ keep stubs |
| BBP multi-service live smoke | ❌ pending |
| Slim DuplexReActAgent further | ⏳ optional |

### Local / BBP gates
- `mvn -DskipTests compile` + adapter/hydrate/spike tests
- BBP `system_agent_service` (+ media) compile against installed jar

### Remaining optional cleanup
- No-op / shrink `UaCommitHelper` bodies; collapse `SessionUaGate` if unused at runtime
- Delete `RemoteA2aStreamBridge` after confirming zero java-legacy ability A2A hits
- JNI for `McpAsyncTaskOperations.cancelTask` (currently stub → false)
