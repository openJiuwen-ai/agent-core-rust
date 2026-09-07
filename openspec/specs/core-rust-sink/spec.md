## ADDED Requirements

### Requirement: core module logic SHALL sink to rust native with java thin interface

Each `com.openjiuwen.core` module's core logic SHALL be sunk to rust native via JNI bridge, while the java class retains its public API (class name, package, method signatures, fields) unchanged for `openjiuwen_demo` consumption. The java method body SHALL call native methods backed by rust implementations in `crates/openjiuwen-core/src/`.

#### Scenario: demo-used class becomes thin interface

- **WHEN** a demo-used core class (e.g. `foundation.tool.Tool`, `controller.react.ReactLoop`) is sunk
- **THEN** the java class SHALL keep its public method signatures and fields unchanged, and its method bodies SHALL delegate to `private native` methods backed by a `Jni*` bridge in `crates/openjiuwen-jni/src/`

#### Scenario: rust implementation is the single source of core logic

- **WHEN** a core class is sunk to rust
- **THEN** the rust crate `crates/openjiuwen-core/src/` SHALL hold the authoritative core logic, and the java class SHALL contain no remaining core logic (only thin delegation)

### Requirement: Sinking order SHALL follow dependency-bottom-first with foundation before session/context

The 9 core modules SHALL be sunk in 6 stages ordered by dependency bottom-first. `foundation` (llm + tool) SHALL sink in stage 1 before `session`/`context` (stage 2), because `context` depends on `foundation` in 38 places — sinking `foundation` first lets `context` use rust foundation directly instead of 38 JNI callbacks to java foundation.

#### Scenario: foundation sinks before context

- **WHEN** stage 1 sinks `common` + `foundation` and stage 2 sinks `session` + `context`
- **THEN** `foundation` rust implementation SHALL be complete and JNI-exposed before `context` sinking begins, so `context` rust code calls rust foundation directly with zero JNI callbacks to java foundation

#### Scenario: mcp/tasks deferred due to unsunk controller/singleagent dependency

- **WHEN** stage 1 sinks `foundation` and `foundation/tool/mcp/tasks` (14 classes) + `CockpitMcpTool` depend on not-yet-sunk `controller`/`singleagent`
- **THEN** those 15 classes SHALL remain java (not sunk, not thinned) in stage 1, and SHALL be sunk in stage 6.3 after `singleagent` (stage 5) is rust-native

### Requirement: POJO data classes SHALL remain java

POJO/data classes in `foundation/llm/schema` (message classes `AssistantMessage`/`UserMessage`/`SystemMessage`/`ToolMessage`/`BaseMessage`/`ToolCall`/`ModelRequestConfig`) SHALL remain java (not sunk to native). The rust side SHALL convert java POJOs to/from rust structs via JSON intermediation (java POJO <-> JSON string <-> rust struct via serde).

#### Scenario: message POJO stays java with JSON-mediated conversion

- **WHEN** rust foundation calls an LLM and needs an `AssistantMessage`
- **THEN** the `AssistantMessage` java POJO SHALL remain a plain java class, and a `JniMessageCodec` SHALL convert java POJO <-> JSON <-> rust struct with field completeness (role/content/tool_calls/tool_call_id/reasoning_content/usage_metadata/finish_reason)

#### Scenario: ToolCall type-field rename preserved

- **WHEN** a `ToolCall` with `"type":"function"` is converted between java and rust
- **THEN** the rust `ToolCall.type_` field SHALL use `#[serde(rename = "type")]` so serde round-trips the java `"type"` key correctly (preventing the car_control 120303 `invalid messages json` regression)

### Requirement: sysop and workflow SHALL remain java thin shells

The `sysop` (23 classes) and `workflow` (2 classes) modules, though not used by `openjiuwen_demo`, SHALL be retained as java thin shells (public API delegating to rust) rather than deleted, to preserve future `com.openjiuwen.extensions` dependency surfaces and rollback capability.

#### Scenario: unused module classes are not deleted

- **WHEN** stage 2 processes `sysop` and `workflow`
- **THEN** the java classes SHALL NOT be deleted; their public API SHALL delegate to rust via native, remaining available for `extensions` to depend on

### Requirement: Circular dependencies SHALL be decoupled via rust trait with JNI stub transition

The rust-side circular dependency between `controller` and `single_agent` (controller uses single_agent's AbilityManager/AgentCard/ReActAgent; single_agent uses controller's Controller/ControllerConfig/EventHandler) SHALL be decoupled by defining a rust trait (e.g. `AgentPort`) abstracting the capabilities controller needs from singleagent. Stage 3 (controller) SHALL use a JNI-callback stub implementing the trait against java singleagent; stage 5 (singleagent) SHALL replace the stub with a rust-native implementation.

#### Scenario: controller sinks with JNI stub for singleagent dependency

- **WHEN** stage 3 sinks `controller` before `singleagent` (stage 5)
- **THEN** controller rust code SHALL depend on an `AgentPort` trait, with a JNI-callback stub implementing it by calling back into java singleagent, allowing controller to sink without waiting for singleagent

#### Scenario: JNI stub replaced after singleagent sinks

- **WHEN** stage 5 sinks `singleagent` to rust native
- **THEN** the stage-3 `AgentPort` JNI-callback stub SHALL be replaced by a rust-native implementation, eliminating the JNI callback overhead, and stage 6.6 SHALL confirm no stub residue remains

### Requirement: Each stage SHALL be independently verifiable without breaking demo

Each sinking stage SHALL deliver a complete, independently verifiable increment: rust implementation + JNI bridge + java thin-interface conversion + rust jar rebuild + `mvn Jiuwen-BBP rust mode` build + e2e smoke (navi POI 6/6 baseline, carcontrol, cross-domain parallel). A stage SHALL NOT depend on a later stage to function.

#### Scenario: stage gate passes before next stage begins

- **WHEN** a sinking stage completes
- **THEN** `cargo test`, `./build.sh --clean --install`, `mvn Jiuwen-BBP rust mode` BUILD SUCCESS, and e2e smoke (navi POI 6/6) SHALL all pass before the next stage begins

#### Scenario: demo services remain functional throughout

- **WHEN** any stage's sinking changes are applied
- **THEN** `openjiuwen_demo` (unmodified) SHALL continue to serve navi POI, carcontrol, and cross-domain parallel A2A flows without regression relative to the java-mode baseline
