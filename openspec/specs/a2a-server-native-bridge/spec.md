## ADDED Requirements

### Requirement: Rust a2a server SHALL be exposed to Java via JNI

The Rust native a2a server (`crates/openjiuwen-core/src/extension/a2a/server.rs`, axum + `a2a-server-lf`) SHALL be exposed to the JVM via two JNI functions registered on a Java bridge class: `nativeServe(agentCardJson, configJson) -> long handle` (starts the axum server, mounts `POST /a2a/jsonrpc/` and `GET /.well-known/agent-card.json`, returns a handle stored in a server registry) and `nativeShutdown(handle)` (stops the server and drops the handle).

#### Scenario: nativeServe starts the a2a JSON-RPC endpoint

- **WHEN** Java calls `nativeServe` with a valid agentCard JSON and config JSON
- **THEN** the Rust axum server SHALL start within the JVM process, the JSON-RPC endpoint SHALL accept `message/send` / `message/stream` / `tasks/get` requests, and `nativeServe` SHALL return a non-zero handle

#### Scenario: nativeShutdown stops the server

- **WHEN** Java calls `nativeShutdown(handle)` with a previously-returned handle
- **THEN** the axum server SHALL stop accepting requests, the handle SHALL be removed from the registry, and the underlying tokio task SHALL be aborted

### Requirement: OpenJiuwenA2aServer SHALL be a thin Rust-handle wrapper

`com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer` SHALL be refactored to hold a Rust server handle: `build()` constructs the agentCard JSON + config JSON and calls `nativeServe`; lifecycle methods call `nativeShutdown`. The sdk assembly chain (`OpenJiuwenA2aRequestHandler`, `OpenJiuwenA2aAgentExecutor`, `JsonRpcTransportWrapper`, `JsonRpcTransportMetadata`, `MainEventBusProcessorSupport`, `A2aSdkAgentCardFactory`) SHALL be deleted. The class name SHALL be preserved so the starter's `@ConditionalOnClass(OpenJiuwenA2aServer.class)` auto-config condition is unchanged.

#### Scenario: OpenJiuwenA2aServer starts via Rust

- **WHEN** the starter constructs the `openJiuwenA2aServer` bean
- **THEN** `OpenJiuwenA2aServer.build()` SHALL invoke `nativeServe` (not assemble any `org.a2aproject.sdk.*` server classes), and the bean SHALL be ready to serve a2a requests

#### Scenario: sdk assembly classes removed

- **WHEN** the jni jar is compiled after the refactor
- **THEN** `OpenJiuwenA2aRequestHandler`, `OpenJiuwenA2aAgentExecutor`, `JsonRpcTransportWrapper`, `JsonRpcTransportMetadata`, `MainEventBusProcessorSupport`, and `A2aSdkAgentCardFactory` SHALL NOT exist in the jar

### Requirement: a2a client SHALL be re-bridged to Rust without a2a-java-sdk

`com.openjiuwen.extensions.a2a.client.A2ARemoteClient` SHALL be refactored to hold a Rust `JniA2aClient` handle (via `nativeCreate` / `nativeSendMessage` / `nativeSendStreaming` / `nativeGetTask` / `nativeDestroy`) instead of an `org.a2aproject.sdk.client.Client`, preserving the `RemoteClient` SPI consumed by `core/runner/drunner/remoteclient/StreamingRemoteAgent` (including `invokeStreaming` event-by-event callback semantics and `cancelTask` task-id tracking). `JiuwenA2aRemoteClientFactory` and `JiuwenA2aRemoteClientProvider` SHALL be preserved. `A2aClientSpecMapper`, `A2aClientTaskSupport`, and `A2aEventResultMerger` SHALL be sunk to Rust by extending `transformer.rs` (per the dedicated requirement below); the Java classes SHALL be deleted or reduced to thin delegates. `CloudSessionA2ARemoteClient` (cockpit_eval, `extends A2ARemoteClient`) SHALL be refactored in lockstep so its overridden `invoke`/`invokeStreaming`/`cancelTask`/`handleSdkEvent` no longer reference any `org.a2aproject.sdk.*` type.

#### Scenario: A2ARemoteClient delegates to Rust

- **WHEN** `StreamingRemoteAgent` invokes `A2ARemoteClient` to call a remote a2a agent
- **THEN** the call SHALL be serviced by the Rust `JniA2aClient` (not `org.a2aproject.sdk.client.Client`), and `A2ARemoteClient` SHALL compile without any `org.a2aproject.sdk.*` import

#### Scenario: streaming semantics preserved

- **WHEN** `A2ARemoteClient.invokeStreaming` is called with a `Consumer<Map>` event callback
- **THEN** events SHALL arrive from the Rust `nativeSendStreaming` bridge one-by-one (not only as a final aggregated text), and `activeTaskId` SHALL be backfilled from the event stream so `cancelTask` works without an externally-supplied task id

### Requirement: Rust transformer.rs SHALL cover the sunk client-mapping capabilities

`crates/openjiuwen-core/src/extension/a2a/transformer.rs` SHALL be extended to cover the capabilities currently in Java `A2aClientSpecMapper` / `A2aClientTaskSupport` / `A2aEventResultMerger`, so the Java helpers can be deleted. The Rust module SHALL provide: (1) Map↔`AgentCard` bidirectional translation; (2) structured event→Map normalization producing `{task|message|status_update|artifact_update:{task_id,context_id,status,artifact,final,metadata}}`; (3) Map→`Message` granular translation (role / multi-Part / task_id / metadata); (4) `is_terminal_client_event` / `is_terminal_task` public APIs based on the LF SDK `TaskState::is_terminal()`; (5) `extract_task_id` over both event and Map shapes (multi-path: `task.id` / `task.task_id` / `status_update.task_id` / `artifact_update.task_id`); (6) `describe_mapped_event_kind`; (7) URL normalization (`normalize_json_rpc_url` / `resolve_service_base_url` / `strip_json_rpc_path`); (8) structured merge result producing `{status, result_type, task_id}` distinguishing `input_required` vs `completed` with display-status noise filtering. The existing `is_terminal_state` lowercase-match bug (vs LF SDK `SCREAMING_SNAKE_CASE` serialization) SHALL be fixed.

#### Scenario: sunk capabilities behave as the Java helpers did

- **WHEN** the Rust `transformer.rs` functions process the same inputs the Java helpers processed
- **THEN** the outputs SHALL be field-equivalent, verified by a Java-side behavior snapshot test captured before deletion and replayed against the Rust implementation

#### Scenario: terminal-state matching aligns with LF SDK serialization

- **WHEN** a `Task` with `status.state = "TASK_STATE_COMPLETED"` is evaluated for terminality
- **THEN** `is_terminal_task` SHALL return true (matching LF SDK `TaskState::is_terminal()`), and the lowercase-only match SHALL be removed

### Requirement: Java a2a surface SHALL be reduced to openjiuwen_demo-consumed thin interfaces

The `com.openjiuwen.extensions.a2a.*` package SHALL retain only the 13 classes consumed by `openjiuwen_demo` (`JiuwenA2aExtensionBootstrap`, `OpenJiuwenA2aServer`, `A2aAgentCardBuilder`, `A2aAgentHandler`, `A2aServerConstants`, `DeploymentProperties`, `RunnerA2aAgentHandler`, `AgentRegistry`, `RedisA2aTaskStore`, `TransportProperties`, `A2aConstants`, `AgentCardResolver`, `WellKnownAgentCardResolver`); 4 of these (`OpenJiuwenA2aServer`, `A2aAgentCardBuilder`, `RedisA2aTaskStore`, `AgentRegistry`) SHALL be re-bridged to Rust. The remaining ~23 sdk-coupled or unconsumed classes SHALL be deleted. No class in the jar SHALL import `org.a2aproject.sdk.*`.

#### Scenario: no org.a2aproject.sdk imports remain

- **WHEN** the jni jar is compiled
- **THEN** `grep -r "import org.a2aproject" crates/openjiuwen-jni/java/` SHALL return zero matches

#### Scenario: openjiuwen_demo consumed classes preserved

- **WHEN** `openjiuwen-a2a-spring-boot-starter` and the 5 demo services compile against the jni jar
- **THEN** all 13 consumed a2a classes SHALL be present in the jar

### Requirement: openjiuwen-a2a-spring-boot-starter SHALL not reference org.a2aproject.sdk

The `openjiuwen-a2a-spring-boot-starter` (`AgentCardController`, `A2aJsonRpcController`, `JiuwenA2aRedisTaskStoreConfiguration`, `A2aAgentCardPropertyMapper`) SHALL replace all 7 `org.a2aproject.sdk.*` references with local POJOs/interfaces provided by openjiuwen-jni (AgentCard / AgentCapabilities / AgentSkill / TaskStore / JsonUtil / A2AResponse / JsonProcessingException). The `.well-known/agent-card.json` wire format SHALL remain field-compatible with the prior sdk `AgentCard`.

#### Scenario: starter compiles without a2a-java-sdk

- **WHEN** the starter module compiles after the sdk is removed from the jni jar's transitive classpath
- **THEN** no `org.a2aproject.sdk.*` import SHALL remain in the starter, and `AgentCardController#getAgentCard` SHALL return a local POJO serialized to the same JSON shape

#### Scenario: agent-card.json wire compatibility

- **WHEN** a client GETs `/.well-known/agent-card.json` before and after the change
- **THEN** the JSON field structure SHALL be identical (no added/removed/renamed top-level fields)

### Requirement: Local AgentCard POJO SHALL align field-for-field with Rust a2a::AgentCard

A local `com.openjiuwen.extensions.a2a.spec.AgentCard` POJO (plus nested `AgentCapabilities`, `AgentSkill`, `AgentInterface`, `AgentProvider`, `AgentExtension`, `AgentCardSignature`, `SecurityScheme`, `SecurityRequirement` in the same subpackage) SHALL be introduced, mirroring the Rust `a2a::AgentCard` 14 wire fields (camelCase) field-for-field. It SHALL NOT carry the three Java-SDK-only legacy fields (`url`, `preferredTransport`, `additionalInterfaces`). The starter's `AgentCardController` return type and `A2aAgentCardPropertyMapper` imports SHALL switch to this local POJO. The existing `com.openjiuwen.core.singleagent.schema.AgentCard` (internal identity card, 6 fields) SHALL NOT be reused for A2A manifest purposes.

#### Scenario: local AgentCard matches Rust wire shape

- **WHEN** a local `extensions.a2a.spec.AgentCard` is serialized to JSON
- **THEN** the field set SHALL equal the Rust `a2a::AgentCard` 14 fields (no `url`/`preferredTransport`/`additionalInterfaces`, no `inputParams`/`outputParams`/`id`), and a field-diff against `/.well-known/agent-card.json` SHALL show no added/removed/renamed top-level fields
