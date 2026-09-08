## REMOVED Requirements

### Requirement: jni pom SHALL declare a2a/mcp/jedis/protobuf dependencies

**Reason**: a2a protocol handling sinks to Rust (native server via JNI); the 36 migrated `extensions.a2a.*` classes are reduced to 13 thin Java interfaces, none of which import `org.a2aproject.sdk.*`. The a2a-java-sdk is no longer needed on the jni jar's classpath.

**Migration**: The a2a wire protocol (JSON-RPC server + client) is handled entirely in Rust (`crates/openjiuwen-core/src/extension/a2a/server.rs` + `client.rs`), exposed to Java via `nativeServe` / `nativeShutdown` (server) and the existing `JniA2aClient` (client). `RedisA2aTaskStore` is re-bridged to Rust or a local interface. Remove `a2a-java-sdk-bom`, the 4 `a2a-java-sdk-*` direct deps, the `a2a.sdk.version` property, and `protobuf-java` from `crates/openjiuwen-jni/pom.xml`; keep `jedis` and the MCP set.

## ADDED Requirements

### Requirement: jni pom SHALL NOT declare a2a-java-sdk dependencies

The `crates/openjiuwen-jni/pom.xml` SHALL NOT declare `a2a-java-sdk-bom` (import), `a2a-java-sdk-client`, `a2a-java-sdk-client-transport-jsonrpc`, `a2a-java-sdk-server-common`, `a2a-java-sdk-transport-jsonrpc`, the `a2a.sdk.version` property, or `protobuf-java`. The pom SHALL continue to declare `jedis` and the MCP set (`mcp-bom` imported, `mcp-core`, `mcp-json-jackson2`). The stale comments at `pom.xml:89-93` and `:157-159` (which incorrectly claim no sdk dependency) SHALL be removed or corrected.

#### Scenario: jni jar builds without a2a-java-sdk on the classpath

- **WHEN** `./build.sh --clean --install` builds the jni jar after a2a is sunk to Rust
- **THEN** no `a2a-java-sdk-*` artifact or `a2a-java-sdk-bom` import SHALL remain in `crates/openjiuwen-jni/pom.xml`, and the build SHALL succeed with zero `org.a2aproject.sdk.*` symbols on the compile classpath

#### Scenario: Redis-backed classes still find jedis

- **WHEN** `RedisA2aTaskStore` and any redis-using migrated class compiles
- **THEN** `jedis` SHALL remain declared as a dependency in the jni pom

#### Scenario: MCP-task classes still find the MCP SDK

- **WHEN** the 26 migrated `core.foundation.tool.mcp.tasks` classes compile
- **THEN** `mcp-bom` (import scope), `mcp-core`, and `mcp-json-jackson2` SHALL remain declared in the jni pom
