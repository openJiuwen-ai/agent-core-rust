# Duplex session API for AgentCommonSDK and Android

[Java/JNI duplex API](../duplexagent.README.md) · [Rust session contract](../../core/duplexagent/duplexagent.md) · [简体中文](../../../../../zh/2.开发指南/API文档/jni/duplexagent/session_engine.md)

The desktop JAR, `l2`, `full` and the [device profile](../cokpit_device/cokpit_device_api.md) share local text and audio sessions. Custom SDK ports and the MCP and A2A adapters are available in the desktop JAR, `l2` and `full`. Rust owns session generations, round scheduling, permissions and commits.

## API coverage

The base package is `com.openjiuwen.core`. The `api.session`, `sessionloop` and `sessionadapter` packages below are children of `duplexagent`.

| SDK consumer | Java entry points | Behavior |
| --- | --- | --- |
| Registration, models and tools | `api.session.SessionApi`, `DuplexReActAgent.forSessions`, `sessionloop.SessionEngine.start` | Bind models, output, hooks, matchers, executors and replies using `Definition` and `Bindings` |
| Context and persistence | `SessionEngine.context` / `contextWithArchive`, `SessionApi.Session.AsyncContextEngine` | Load a snapshot per generation, read model and matcher windows, persist and look up receipts by commit |
| Delegation | `sessionadapter.A2aCallAdapter`, `A2aIngressAdapter`, `A2aRpcHandler`, `A2aRpcRequest`, `A2aRpcSend`, `A2aRpcPublisher` | Parse routes and requests, bind tasks by affinity, publish progress and terminal results, query and cancel |
| Discovery and execution | `sessionadapter.McpCallAdapter`, `McpCatalog`, `McpToolDescriptor`, `McpPayload`, `McpResult` | Negotiate protocol versions, verify catalog versions, prepare arguments, poll tasks and decode results |
| Host HTTP and stream callbacks | `sessionadapter.RpcTransport`, `RpcCallbacks`, `RpcHttpResponse`, `McpHttp`, `A2aHttp`, `A2aHttpRequest`, `foundation.tool.mcp.client.McpHttpWire` | Use native HTTP or supply a host transport with synchronous responses, chunk callbacks and cancellation |
| Conditions | `awareness.expression.ExpressionEngine.evaluate` | Evaluate an expression with optional variables. An empty condition is true. Syntax and evaluation failures raise subclasses of `ExpressionError` |

Tests also use the existing `ModelContext`, message classes, `ToolCall` and `ToolInfo`. The bytecode inventory below lists individual nested types, constructors, fields and overloads.

For catalog discovery, `A2aCallAdapter.rpc` accepts an empty or relative path and appends `/a2a/jsonrpc` unless the path already ends in `/jsonrpc`. Dispatch still requires a valid HTTP(S) address. Candidate instances must be absolute, and HTTPS services require HTTPS instances.

## SDK sessions

Supply the model, tools, output and context for SA and DA through `DuplexReActAgent.forSessions(definition, bindings)`. Keep the agent until service shutdown. Refresh registered capabilities before opening sessions. This example assumes the caller supplies the definition, bindings, scope and inputs.

```java
var agent = DuplexReActAgent.forSessions(definition, bindings);
var session = agent.openSession(scope, Map.of()).toCompletableFuture().join();
var first = session.submit(u1);
var next = session.submit(u2);
```

Seven-argument `SessionApi.Bindings` defaults to `ReceiptBoundary.COMMIT`. U2 may arrive while the tool from U1 is running. Later answers still reach `SessionOutput.Endpoint`. To wait for associated tools, output and writes, pass `ReceiptBoundary.AFTER_FOLLOW_UPS` as the eighth argument. DA uses delegation termination. `completed()` reports status. Keep endpoints until delivery finishes, then release the session and close the agent.

`sessionadapter.RemoteAgent` offers `invoke` and `stream`. Pass the same proxy to `A2aCallAdapter` to share A2A requests, task control and connection cleanup. SA can combine results from several DAs while DA merging stays disabled. Use `release(scope)` to separate generations of a reused session.

### Request edits

`SessionApi.Input.editableAttribute(String key)` checks whether a business hook may edit a request attribute. It returns `false` for null or blank keys, identity, routing, budget and internal fields, and keys starting with `persist.`, `reference.`, `env.`, `sdk.` or `rail.`. The `rail.request.` namespace is editable. Change the text via the `Input.text()` returned by `Hooks.beforeInvoke`. Assigning `query` directly has no effect. Changing a protected field discards the whole edit.

In `Definition.configJson`, `historyLoadTimeoutMs` defaults to 2000 ms. To continue when a required matcher times out, register it in PRE and set, for example, `{"requiredMatchers":["guard"],"passOnMatcherTimeout":["guard"]}`. Explicit denial and callback errors still block execution. See the [Rust session contract](../../core/duplexagent/duplexagent.md).

### Stage ports and asynchronous archiving

- Implement `SessionApi.StageHookProvider` or `StageToolProvider` on an existing hook or tool executor. Each instance binds once. The engine dispatches a stage only once. `HookContext` carries scope, generation, liveness and payload. `metadataKeys()` accepts only editable business keys. `rail.request.*` is included by default.
- `StageTools.afterToolCall` buffers ordered side effects per projection. `confirm` applies only the approved projection, `revoke` withdraws its grant, and `releaseGroup` frees temporary bindings on group retirement.
- `SessionEngine.contextWithArchive(load, read, prepare, persist, lookup)` prepares an entire segment outside the mailbox. `ArchiveResult` must preserve the request key, message identities, order and reserved metadata. On timeout or failure, a live round falls back to the whole original draft. `Snapshot.withSegment` derives a new snapshot and preserves prior history. Custom `SessionApi.ArchiveEngine` implementations must keep the prior prefix, publish the approved segment atomically in `publishPrepared` and schedule persistence only once per write.

## Sessions and receipts

1. Call `DuplexReActAgent.forSessions` with the `SA` or `DA` role. A `DA` requires a replies port. Startup validates configuration and matcher names. Publish changes with `DuplexReActAgent.reloadDefinition`.
2. Call `DuplexReActAgent.refreshCapabilities(tenantId, source)` with the registered executor name, then `openSession(scope, initialContext)`. Concurrent opens of the same scope return one Java object per generation. Old callbacks cannot write to a reopened session.
3. `Session.submit(input)` returns a `RequestReceipt`. Observe `admitted()` and `completed()` independently and inspect `Receipt.status()` and `reason()`. Report model frames to `FrameSink` and versioned tool results to `BoundCall`. Host callbacks can run on different threads. Respect the remaining budget and the validity check supplied as a `BooleanSupplier`.
4. `Session.cancel(target, reason)` requests cancellation. Confirm physical termination through `Handle.stopped()`. Retained tool channels remain bound to their original mailbox for duplicate and late reports. If an A2A receiver throws, the reply remains unacknowledged and retries keep the original receipt identifier. Incoming cancellations return a stage through `A2aRpcRequest.control()` so the receiver thread can proceed while terminal delivery is in progress.
5. Await `Session.release(reason)` or observe eviction through `released()`. Call `agent.close()` during shutdown. Avoid waiting synchronously on the same session inside a callback.

For a single delegated tool, when the `WORKING` report includes prepared text, Rust sends the progress receipt after accepting the local tool result. If the terminal result arrives first and supersedes the pending progress, the host receives only the terminal reply. Status messages without prepared text and `CONTROL` notifications for multi-tool groups still go through immediately.

[SessionEngineTest](../../../../../../crates/ffi/jni/java-test/com/openjiuwen/jni/SessionEngineTest.java) includes a complete offline host and teardown. [SessionAdapterTest](../../../../../../crates/ffi/jni/java-test/com/openjiuwen/jni/SessionAdapterTest.java) exercises expressions, catalog versions and delegation queries.

### MCP and A2A

`McpPayload.requestSchema(metadata, tool)` selects a nonempty schema for one tool under `_input_schema`. `McpCallAdapter` overloads accept a per-client `McpTaskStatusMessagePolicy` and a `ControlAuth` provider. Customize queue tokens while preserving the original message. Stop requests use a separate credential refresh budget. One retry is allowed only after an explicit HTTP 401 with no result frames and changed credentials.

`RpcTransport.Failure` classifies errors by cause. For a bound task, only an early normal EOF or transport I/O interruption allows a single lookup at the original endpoint. Timeouts, cancellation, protocol errors, peer rejections and local delivery failures never replay the original request.

## Check the SDK and package local golden services

Use WSL Ubuntu, Rust 1.86 or newer, JDK 21, Maven 3.9 and Python 3. Prepare the Jiuwen-BBP offline Maven cache including the deployment POM selected by its BOM. The golden runner also needs its Python virtual environment. These commands assume sibling checkouts. Pass `--cache` for a different Maven cache.

```bash
# Run in Bash at the jiuwen-core root
cargo build --locked --release -p openjiuwen-jni
mvn -o -B -f crates/ffi/jni/pom.xml -Dnative.target.dir="$PWD/target/release" -Dmaven.resources.overwrite=true -DskipTests package
python3 crates/ffi/jni/scripts/agent-common-sdk.py --bbp-root ../Jiuwen-BBP --services
```

The [build script](../../../../../../crates/ffi/jni/scripts/agent-common-sdk.py) copies tracked sources from the current worktree into a temporary directory. It compiles the SDK against the Java reference, excludes both old kernel JARs at runtime and checks the classpath in each Surefire report. It then recompiles SDK production and test sources against the JNI dependency alone. Spring Boot packages retain the host's third-party libraries. Omit `--services` for SDK checks only.

Outputs are under `crates/ffi/jni/target/agent-common-sdk/`.

- `interfaces.csv` lists the owner class, member, JVM descriptor and production and test callers. An empty member denotes a type reference. The [scanner](../../../../../../scripts/ci/check-agent-common-sdk-jni.py) reads compiled classes and cannot discover dynamically assembled reflection targets.
- With `--services`, the script uses BBP's component contracts and session evidence reader to check the latest reports, delivery consumption and scheduling policy fields. It then packages the SA, media, navigation and car control services. Each Spring Boot artifact must contain exactly one kernel with a matching digest. The build checks for duplicate SDK-referenced classes in the other dependencies. A probe opens a session, commits a turn and releases the session through the Spring Boot class loader without opening service ports.
- `golden-rust` forwards the original `golden_wsl.sh` arguments. It selects these JARs on startup and on each case-specific restart. SDK, SA and extension component tests use an isolated Maven repository and the JNI runtime within this process tree. The repository contains SDK and extension modules from the same source tree for tests selecting individual modules with `-pl`. Maven can run in the module directory or use `-f AgentCommonSDK/pom.xml` from the BBP root. Rebuild the launcher after moving checkouts or changing JDKs.
- With the catalog probe enabled (`CATALOG_SESSION_DIR`), both car control instances use ` - ` between the console prefix and message by default. This lets the catalog read the original `[SESSION]` events. Keep a compatible separator if you set `LOGGING_PATTERN_CONSOLE`. Cases such as `S-94a` start their own model mock. Set `NODE_BIN` to a compatible Node.js executable, such as Node.js 22. The default is `node` on `PATH`.
- AIEE supplies the input schemas for vehicle tools. When reusing local services or prebuilt packages, check that the vehicle catalog matches the current BBP sources. If `set_window_open` returns `INVALID_TOOL_ARGUMENTS` before dispatch, inspect `mcp-services/carcontrol-agent-mcp.json` inside the AIEE package. The current catalog lists valid positions under `position.items.enum`. Older versions used `position.enum`, which compares the entire array with individual strings. Rebuild and restart AIEE and the vehicle services if the catalog is stale.
- For cases that reuse a fixed session ID, such as `S-71b`, a model log with `src=fence-retired` means the mock treated a request as a late arrival from a previous case. The standard script reset retains retired IDs. After the batch finishes, use the BBP stack script to restart `model-mock` on the dedicated local test stack before rerunning the case.
- Some local cases configure a search delay without a result. In that situation `mock-mcp` can call an external search service and network timeouts can change the order of tool replies. For offline runs, unset `TAVILY_API_KEY` and point `OPENJIUWEN_API_CONFIG` at a temporary JSON file containing `{}` only for the `mcp` mock process. It will use its built-in local search results. Keep the usual configuration for other services.

Run the following commands in Bash at the **jiuwen-core root**. The harness check runs without starting services. Before a real sweep, stop any existing Java stack using the Jiuwen-BBP procedure so the runner cannot reuse old processes. A full sweep needs the local services and model configuration and starts the stack and writes reports following the original runner.

```bash
crates/ffi/jni/target/agent-common-sdk/golden-rust --check-harness
# Run only the selected cases and retain the first verdict
crates/ffi/jni/target/agent-common-sdk/golden-rust --only S-01,S-02,S-03 --jobs 1 --retries 0
# Run a full sweep when the stack configuration is ready
crates/ffi/jni/target/agent-common-sdk/golden-rust
```

Check `java.class.path` in the Surefire XML to confirm that `agent-core-rust` is the only external kernel JAR. Some contracts run tests directly in the `openjiuwen_extension` source modules. Maven places `target/classes` ahead of external JARs, so those tests still execute the tested module’s Java code. From the jiuwen-core root, independently verify the Rust protocols, sessions and MCP transport failures with these commands.

```bash
cargo test --locked -p openjiuwen-core --test duplex_alignment
cargo test --locked -p openjiuwen-core --lib mcp_transport_failures
```

If `test_selected_methods_run_once_and_preserve_their_xml` flags freshly generated synthetic reports as stale, check the precision of timestamps on the WSL temporary filesystem. Create a fresh empty directory under the Windows temporary directory mounted in WSL. Run `--check-harness` with `PYTEST_ADDOPTS="--basetemp=<new-directory>/pytest"` for that invocation. Pytest clears the specified subdirectory, so never point it at existing data. Keep the default `TMPDIR` and the original freshness check.

`-Dopenjiuwen.session.trace=true` enables `[SESSION]` and `[RPC]` events. Tracing is off by default. Session events can contain the original conversation. Session and RPC timestamps (`at`) and scheduling deadlines use the same process-local monotonic nanosecond clock. Use these values only for comparisons within one process. RPC events report correlation fields, methods, time budgets and command information. When tracing is enabled, `RpcTransport.Observer` receives pre-exchange notifications through `ServiceLoader`. Its callback should return promptly. Only the isolated media test bundle supplies the catalog polling barrier.

## Local text and voice integration

The desktop JAR and the `l2`, `full` and `cockipt_device` profiles provide `DuplexReActAgent`. Use `ReactRuntimeConfig.builder()` to set `reactConfig`, the system prompt and `llmStreaming`. The card ID must be nonblank and match `agentId` when supplied. `getConfig()` exposes a `DuplexControllerConfig` with atomic session commits enabled. `configure` accepts this config or a map containing only `enableSessionUaAtomicity=true`. Before opening the first session use `agent.configure(Map.of("mergeWaitMs", 2000L, "mergeWindowExtendMs", 0L))` to fix the window. `getController()` exposes the card, configuration and abilities. The Java task scheduler is absent.

Choose the window and progress policy before the first session opens. For example, `agent.configure(Map.of("mergeWaitMs", 2000L, "mergeWindowExtendMs", 0L, "timeoutSettleEnabled", false))` delivers completed groups on timeout and waits for actual results for the rest. Durations are nonnegative milliseconds and timeout progress defaults to enabled. Register local tools with `Runner.resourceMgr().addTool(tool, agentId)` and declare them with `agent.getAbilityManager().add(tool.getCard())`.

This fragment assumes a configured local agent, input, observer and optional `SessionApi.Matcher voiceRejector`. It waits on a separate worker to show the order. Use `thenCompose` in the host so the next input can arrive before the previous one finishes.

```java
import com.openjiuwen.core.duplexagent.api.session.SessionApi;
import java.util.Map;

agent.forSessions();
var session = agent.openSession(agent.scope(sessionId), Map.of()).toCompletableFuture().join();
SessionApi.Matcher matcher = pcm == null ? null : voiceRejector;
try (var endpoint = agent.bind(session, turnId, message, pcm, optionsJson, observer, matcher)) {
    var request = session.submit(endpoint.input());
    var receipt = request.completed().toCompletableFuture().join();
}
```

- Android and AgentCommonSDK share `JniSession`. Use `forSessions()` with an existing local model and tools. The overload `forSessions(waitMs, extendMs)` sets the nonnegative millisecond window before the first open. SDK hosts supply their ports through `forSessions(definition, bindings)`. Reopening the same scope on one instance reuses the session for that generation.
- `bind(session, turnId, message, pcm, optionsJson, observer)` binds one input. For text, pass a nonblank `query` and two `null` audio arguments. For speech, set `query` to the transcript and optionally include `utterance_id`. Pass a PCM16 segment and JSON containing `fcEndpoint`, `fcModel` and `fcSystemPrompt`. Audio defaults to 16000 Hz mono. The turn ID must be nonblank. Bindings belong to one agent and generation.
- Submit text and speech directly. In the formal user round, `AsyncReactLoop` starts the main model and RACE matchers concurrently. The overload `bind(session, turnId, message, pcm, optionsJson, observer, matcher)` associates one optional `SessionApi.Matcher` with this voice input. Use `null` for model-only behavior. Binding starts no inference. Text and tool rounds skip this rejector.
- Return an asynchronous result promptly. Only a timely silent `HIT` with no calls can veto the FC plan. Use `DuplexReActAgent.rejectVoice()` for this answer. Failures, timeouts, `MISS` and invalid hits leave the decision to the model. Rejection commits the user input followed by `<silent/>` and discards the losing plan. The host preserves previous playback and submitted tools.
- Local voice bindings default to `duplex.preemptActiveRound=false` in `Input.attributes`. The input queues immediately with its own deadline and merge ordering. It cannot preempt active inference or cancel a pending retry. A previous turn waiting only on tools does not block the next user round. Text and inputs without this attribute keep the default preemption policy.
- For continuous speech, pass `"interruptibleTool":"tool_name"` in `optionsJson`. A nonblank name enables preemption and sets `duplex.rejoinTool`. The next plan for that tool can merge an interrupted, unspoken batch of terminal results into a window of the same configuration version. The original deadline must fall strictly after the window ends, including the extension configured when the new input arrived. Merging preserves the original deadline and never runs tools again. Progress, retries and delegations are excluded.
- `ObservedSession.evaluate(input)` remains available for explicit read-only evaluation of SA inputs without `replyTo`. It returns an `Answer` without committing history or executing tools. Submit directly when using the voice rejector.
- The `Function<String,String>` observer runs synchronously on native workers. Avoid waiting on the same session. `batch.results` carries only the current batch of `call_id`, `name` and `output` values. For text, return `null` to continue with the model, an empty string for silence or a nonempty reply. Speech tools emit `calls` and `result`. Each `seal` includes `source`, `cursor`, `reason`, `text`, `hasTools` and `matcher` (the winning matcher name, if any). One input can have several seals. Read the response from seals and check the `status()` and `reason()` of the `admitted()` and `completed()` receipts separately.
- After submission use `session.cancel(new Target("INPUT", request.inputId()), reason)`. Close the endpoint on completion, timeout, cancellation, rejection or failure. Call `session.release(reason)` to end the session and `agent.close()` to dispose of the instance.

Both Android demos use a shared host to select the active input, bind result templates, restore earlier replies and drive TTS and DVM. Upgrade the host and AAR together.

### Restoring history across instances

Alternatively, call `DuplexReActAgent.withHistoryStore(Checkpointer store, UserText texts)` before opening a local session to enable per-instance storage. `store.save`, `recover` and `clear` write, read and delete Rust duplex v1 JSON strings by scope. Return `null` on a miss. Keep this format separate from Java kernel history. `UserText.resolve(scope, user)` can provide late transcripts concurrently for user rows in the current model or matcher window. Null or blank values keep the original. The callback must avoid blocking and session reentry. External bindings, active or closed instances throw `IllegalStateException`.

Call `enableSessionCheckpoint(true)` on `ReactRuntimeConfig.builder()` and check `isSessionCheckpointEnabled()` on the resulting configuration. By default, the option is off, history lives with the instance and `agent.releaseSession(id)` also calls `Runner.release(id)`. This option leaves the SDK's custom context port unchanged.

1. Storage defaults to process memory. For restart recovery, configure `RunnerConfig.builder().checkpointerConfig(...)` before `Runner.start()`. Set `type=persistence` with `db_type=sqlite` and the same absolute `db_path` in `conf`.
2. Wait for the terminal result, close attached runtimes, then call `agent.close()`. Enable checkpoints on the next instance and reuse the card ID and session ID to recover committed exchanges, interruption markers and tool results. Committed rejections include the transcript and `<silent/>`. In-flight tools are never replayed. Use distinct session IDs for separate users and conversations.
3. With the option enabled, `agent.releaseSession(id)` deletes only that duplex checkpoint. Ordinary ReAct history with the same ID is preserved. Calling `Runner.release(id)` alone leaves the duplex history intact. A conflicting writer or deletion failure raises `IllegalStateException`. Stop the original writer before switching processes.
