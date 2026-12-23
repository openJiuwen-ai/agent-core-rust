package com.openjiuwen.jni;

import com.openjiuwen.core.common.schema.BridgeMappers;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * JNI wrapper for the Rust duplex {@code DuplexReActAgent}.
 *
 * <p>Thin bridge (mirrors {@link JniControllerAgent}): holds a rust agent-id
 * handle in the {@code DUPLEX_REACT_AGENT_REGISTRY} and delegates
 * invoke/stream/configure/getConfig to the rust
 * {@code DuplexReActAgent}. The duplex java
 * {@code DuplexReActAgent} (in {@code com.openjiuwen.core.duplexagent})
 * wraps this bridge so the demo agents (which {@code extends
 * DuplexReActAgent}) run unmodified on the rust-native agent.
 *
 * <p>All I/O is JSON strings. {@code configJson} carries the serde-able
 * {@code ReactRuntimeConfig} fields ({@code react_config}/{@code system_prompt}
 * /processors/history/...); the strategy-object fields (formatters/loader) are
 * {@code Arc<dyn Trait>} (not serde-able) and take rust defaults in
 * {@code nativeCreate} - faithful for agents that don't customise those
 * formatters (NaviAgent); custom-formatter agents (SystemAgent) defer the
 * java-&gt;rust formatter bridge to a later phase.
 *
 * <p>Rail/callback dispatch: the 4-arg {@link #dispatchCallback} is the
 * duplex counterpart of {@link JniReActAgent#dispatchCallback}, the only
 * difference being it sets {@code ctx.agent = agent} (the Java
 * {@code DuplexReActAgent} instance passed at register time). This lets
 * delegation rails ({@code InFlightLocalToolInterruptRail}) reach
 * {@code ctx.getAgent().getDuplexController().getConfig()} on the rust path.
 * The singleagent 3-arg {@link JniReActAgent#dispatchCallback} is untouched —
 * fully isolated.
 */
public class JniDuplexReActAgent {
    private static final Logger LOG = LoggerFactory.getLogger(JniDuplexReActAgent.class);
    private String agentId;

    static {
        NativeLibLoader.load();
    }

    public JniDuplexReActAgent(String id, String name, String description, String configJson) {
        this.agentId = nativeCreate(id, name, description, configJson);
    }

    private native String nativeCreate(String id, String name, String description, String configJson);

    /**
     * Invoke the duplex agent (non-streaming) with JSON inputs.
     * Returns the {@code ControllerOutputConverter.toInvokeResult} JSON.
     *
     * @param inputsJson      JSON with "query" and optional "conversation_id"
     * @param conversationId  optional conversation ID (null if none)
     * @return JSON result string
     */
    public native String invoke(String inputsJson, String conversationId);

    /**
     * Stream the duplex agent output - returns a JSON array of
     * {@code ControllerOutputChunk} (collect-all; incremental SSE is a later
     * refinement).
     *
     * @param inputsJson      JSON with "query" and optional "conversation_id"
     * @param conversationId  optional conversation ID (null if none)
     * @return JSON array of {@code ControllerOutputChunk} objects
     */
    public native String stream(String inputsJson, String conversationId);

    /**
     * True streaming variant of {@link #stream}: pushes each
     * {@code ControllerOutputChunk} to the {@link JniStreamCallback} as the
     * rust {@code DuplexController::stream} yields it, instead of collecting
     * all chunks into a JSON array. The {@code payloadJson} passed to
     * {@link JniStreamCallback#onChunk} is the whole serialized
     * {@code ControllerOutputChunk} ({@code {index, type, payload,
     * last_chunk}}), so the java caller hydrates it the same way the
     * collect-all {@link #stream} path does (see
     * {@code DuplexReActAgent.parseStreamChunks}).
     *
     * <p>Mirrors {@link JniReActAgent#streamCb}. Returns a
     * {@code {"result_type":"streamed","output":""}} marker when the stream
     * completes (all chunks already delivered via the callback).
     *
     * @param inputsJson      JSON with "query" and optional "conversation_id"
     * @param conversationId  optional conversation ID (null if none)
     * @param callback        receives each chunk incrementally
     * @return a streamed-completion marker JSON, or a JSON error
     */
    public native String streamCb(String inputsJson, String conversationId,
                                  JniStreamCallback callback);

    /**
     * Configure the agent with a JSON config string (object map merge).
     * Returns {@code {"configured": true}} on success or a JSON error.
     *
     * @param configJson JSON object map of {@code ControllerConfig} properties
     * @return JSON result string
     */
    public native String configure(String configJson);

    /**
     * Bind the Java {@code DuplexReActAgent} host so Rust background-completion
     * publish can call {@link #formatBackgroundCompletionQuery} (demo
     * {@code 【后台委派完成】} formatter lives only on Java {@code ReactRuntimeConfig}).
     */
    public native void bindJavaHost(Object hostAgent);

    /**
     * Format synthetic U* via the bound host's
     * {@code ReactRuntimeConfig.getBackgroundCompletionQueryFormatter()}.
     * Called from Rust; returns {@code null} on failure (Rust falls back to DEFAULT).
     */
    public static String formatBackgroundCompletionQuery(Object hostAgent, String payloadJson) {
        if (hostAgent == null || payloadJson == null || payloadJson.isBlank()) {
            throw new IllegalStateException("formatBackgroundCompletionQuery() returned no value");
        }
        try {
            if (!(hostAgent instanceof com.openjiuwen.core.duplexagent.DuplexReActAgent duplex)) {
                throw new IllegalStateException("formatBackgroundCompletionQuery requires a DuplexReActAgent host");
            }
            com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig rc = duplex.getRuntimeConfig();
            if (rc == null || rc.getBackgroundCompletionQueryFormatter() == null) {
                throw new IllegalStateException("formatBackgroundCompletionQuery requires a backgroundCompletionQueryFormatter");
            }
            @SuppressWarnings("unchecked")
            java.util.Map<String, Object> map = GSON.fromJson(
                    payloadJson, java.util.Map.class);
            com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload payload =
                    com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload
                            .fromMap(map);
            if (payload == null) {
                throw new IllegalStateException("formatBackgroundCompletionQuery requires a non-null payload");
            }
            String formatted = rc.getBackgroundCompletionQueryFormatter().format(payload);
            if (formatted == null || formatted.isBlank()) {
                throw new IllegalStateException("backgroundCompletionQueryFormatter returned a blank query");
            }
            return formatted;
        } catch (IllegalStateException e) {
            LOG.error("formatBackgroundCompletionQuery: " + e.getMessage());
            throw new IllegalStateException("formatBackgroundCompletionQuery() returned no value");
        }
    }

    /**
     * Format synthetic in-flight T*A* via the bound host's
     * {@code ReactRuntimeConfig.getInFlightSyntheticTaFormatter()}. Called from
     * Rust; returns snake_case JSON (GSON policy matches rust serde) or
     * {@code null} on failure (Rust falls back to DEFAULT).
     */
    public static String formatInFlightSyntheticTa(Object hostAgent, String toolName, String userQuery) {
        if (hostAgent == null) {
            throw new IllegalStateException("formatInFlightSyntheticTa() returned no value");
        }
        try {
            if (!(hostAgent instanceof com.openjiuwen.core.duplexagent.DuplexReActAgent duplex)) {
                throw new IllegalStateException("formatInFlightSyntheticTa requires a DuplexReActAgent host");
            }
            com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig rc = duplex.getRuntimeConfig();
            if (rc == null || rc.getInFlightSyntheticTaFormatter() == null) {
                throw new IllegalStateException("formatInFlightSyntheticTa requires an inFlightSyntheticTaFormatter");
            }
            com.openjiuwen.core.duplexagent.schema.SyntheticTaContent content =
                    rc.getInFlightSyntheticTaFormatter().format(toolName, userQuery);
            if (content == null) {
                throw new IllegalStateException("inFlightSyntheticTaFormatter returned no content");
            }
            return GSON.toJson(content);
        } catch (IllegalStateException e) {
            LOG.error("formatInFlightSyntheticTa: " + e.getMessage());
            throw new IllegalStateException("formatInFlightSyntheticTa() returned no value");
        }
    }

    /**
     * Load session-history seed messages via the bound host's
     * {@code ReactRuntimeConfig.getSessionHistoryLoader()}. Called from Rust;
     * returns a snake_case JSON array of {@code BaseMessage} or {@code null}
     * (Rust falls back to empty seeds).
     */
    public static String loadSessionHistory(Object hostAgent, String agentId, String sessionId) {
        if (hostAgent == null) {
            throw new IllegalStateException("loadSessionHistory() returned no value");
        }
        try {
            if (!(hostAgent instanceof com.openjiuwen.core.duplexagent.DuplexReActAgent duplex)) {
                throw new IllegalStateException("loadSessionHistory requires a DuplexReActAgent host");
            }
            com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig rc = duplex.getRuntimeConfig();
            if (rc == null || rc.getSessionHistoryLoader() == null) {
                throw new IllegalStateException("loadSessionHistory requires a sessionHistoryLoader");
            }
            java.util.List<com.openjiuwen.core.foundation.llm.schema.BaseMessage> msgs =
                    rc.getSessionHistoryLoader().load(agentId, sessionId);
            if (msgs == null) {
                throw new IllegalStateException("sessionHistoryLoader returned no messages");
            }
            return GSON.toJson(msgs);
        } catch (IllegalStateException e) {
            LOG.error("loadSessionHistory: " + e.getMessage());
            throw new IllegalStateException("loadSessionHistory() returned no value");
        }
    }

    /**
     * Cancel a remote A2A task by id, mirroring gold
     * {@code RemoteAgentDelegationRail.cancelRemoteTaskQuietly}: look up the
     * remote agent instance by {@code remoteAgentId} on
     * {@code Runner.resourceMgr()} and call {@code cancelRemoteTask(taskId)}
     * on it. Invoked from Rust over JNI when a cross-agent pending switches
     * (old DA's stream is cancelled so it does not hang until timeout).
     * <p>
     * Best-effort: never throws into Rust (a failing cancel is logged and the
     * pending row is cleared either way).
     */
    public static void cancelRemoteTask(String remoteAgentId, String taskId) {
        if (remoteAgentId == null || remoteAgentId.isBlank()
                || taskId == null || taskId.isBlank()) {
            return;
        }
        try {
            Object agent = com.openjiuwen.core.runner.Runner.resourceMgr().getAgent(remoteAgentId);
            if (agent instanceof com.openjiuwen.core.runner.drunner.remoteclient
                    .A2aCapableRemoteAgent remote) {
                remote.cancelRemoteTask(taskId);
            }
        } catch (IllegalStateException e) {
            LOG.error("cancelRemoteTask(agentId=" + remoteAgentId
                    + ", taskId=" + taskId + "): " + e.getMessage());
        }
    }

    /**
     * Get the agent config as JSON (the merged {@code ControllerConfig}).
     */
    public native String getConfig();

    /**
     * Add a tool card's schema to the Rust agent's ability manager (2c-β-4
     * tool schema bridge). The duplex ReactLoop queries the Rust
     * {@code duplex_ability_manager.list_tool_info()} for the LLM, but the
     * Java demo registers tools on the Java {@code DuplexAbilityManager}
     * (a separate instance) — so the LLM saw an empty list and never
     * tool_called. {@code BridgingDuplexAbilityManager.addSingle} double-writes
     * (super + this) so the card schema lands on the Rust shared inbox too.
     * Tool *instances* stay on the Java {@code Runner.resourceMgr()}; dispatch
     * bridge is a later cut — this only forwards the schema.
     *
     * @param toolCardJson the tool card JSON (snake_case keys: name/id/
     *                     description/input_params)
     * @return JSON result string ({@code {"added": "<name>"}} on success)
     */
    public native String addTool(String toolCardJson);

    /**
     * Remove a late-registered tool card (by name) from the duplex agent's
     * shared inbox, so the LLM's tool list stops advertising it.
     * <p>Counterpart of {@link #addTool(String)}; used when a rail carrying
     * the card is unregistered. Executable instances live in the process-global
     * {@code Runner.resourceMgr()} and are not touched here.</p>
     *
     * @param toolName the tool's name (the key used by {@code addTool})
     */
    public native void removeTool(String toolName);

    /**
     * Execute tool calls via the rust {@code DuplexAbilityManager}
     * (thin-shell Phase-4). Request JSON:
     * {@code {tool_calls:[...], session_id?, tag?}}. Success returns a JSON
     * array of {@code {result, tool_message}} entries; errors use the usual
     * {@code result_type:error} envelope.
     *
     * <p>Rust-live invoke/stream already executes tools in-process; this is
     * for leftover Java callers ({@code BridgingDuplexAbilityManager.execute}).
     */
    public native String executeTools(String requestJson);

    /**
     * Enqueue a background-delegation-complete synthetic InputEvent on the rust
     * duplex controller (session looked up / created by {@code sessionId}).
     *
     * @param sessionId   conversation / session id
     * @param payloadJson {@link com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload#toMap()} JSON
     * @return {@code {"published":true}} or error JSON
     */
    /**
     * Install the demo {@code McpAsyncTaskResultSink} on the rust duplex ability
     * manager so background-completion {@code publish_completion} can emit
     * {@code background_delegation_complete} to async-events.
     *
     * @param sink demo sink (e.g. AsyncResultRegistry), or {@code null} to clear
     */
    public native void setMcpAsyncTaskResultSink(Object sink);

    /**
     * Push the DA MCP resume-hint template into the rust ability-manager prompt
     * config ({@code McpInputRespRail} builds the resume hint with it). Blank
     * templates are rejected on the rust side (mirrors the Java setter).
     *
     * @param template custom resume-hint template with {@code {mcp_task_id}} etc. placeholders
     */
    public native void setDelegateResumeHintTemplate(String template);

    public native String publishBackgroundComplete(String sessionId, String payloadJson);

    /**
     * Enqueue a remote-delegation-progress synthetic InputEvent on the rust controller.
     *
     * @param sessionId   conversation / session id
     * @param payloadJson rust-shaped {@code RemoteDelegationProgressPayload} JSON
     * @return {@code {"published":true}} or error JSON
     */
    public native String publishRemoteProgress(String sessionId, String payloadJson);

    /**
     * Enqueue an MCP async task progress synthetic InputEvent on the rust controller.
     *
     * @param sessionId   conversation / session id
     * @param payloadJson notify-map JSON ({@code McpAsyncTaskProgressPayload#toNotifyMap()})
     * @return {@code {"published":true}} or error JSON
     */
    public native String publishMcpProgress(String sessionId, String payloadJson);

    /**
     * Register a rail/callback for a specific event, plus the Java
     * {@code DuplexReActAgent} instance to dispatch back into as
     * {@code ctx.agent}. Wraps the Java {@code callback}
     * (a {@code Consumer<AgentCallbackContext>}) as a Rust {@code AgentRail}
     * and registers it via {@code register_rail}. The Rust react_loop fires
     * the matching event method; the rail then calls back into Java with an
     * {@code AgentCallbackContext} whose {@code agent} field is set to the
     * passed {@code agent} (the Java {@code DuplexReActAgent}).
     *
     * @param eventOrdinal  the {@link com.openjiuwen.core.singleagent.rail.AgentCallbackEvent#ordinal()}
     * @param callback      Java {@code Consumer<AgentCallbackContext>} (opaque Object)
     * @param agent         the Java {@code DuplexReActAgent} instance (its {@code this});
     *                      set as {@code ctx.agent} so delegation rails reach it
     * @param priority      lower runs first (currently unused)
     */
    public native void registerCallback(
            int eventOrdinal, Object callback, Object agent, int priority);

    /**
     * Dual-write: register a Java matcher into the rust {@code MatcherRegistry}.
     */
    public native void addMatcher(JniTaskMatcher matcher);

    /**
     * Dual-write: register a duplex task executor into the rust scheduler.
     */
    public native void addTaskExecutor(String taskType, JniDuplexTaskExecutor executor);

    /**
     * Destroy the agent - removes it from the registry.
     */
    public native void destroy();

    /**
     * Forward a mid-flight A2A progress event (from the streaming callback of
     * {@code executeSingleToolCallWithA2a}) into rust core
     * {@code remote_a2a_progress_speak_bridge}. Mirrors Java
     * {@code RemoteA2aToolExecutor.execute}'s event callback calling
     * {@code RemoteA2aProgressSpeakBridge.forward}.
     */
    public static native void forwardRemoteProgress(String agentId, String toolName, String eventJson);

    public String getAgentId() {
        return agentId;
    }

    /**
     * Bridge helper invoked from Rust (via JNI) when a registered rail fires.
     * Duplex counterpart of
     * {@link JniReActAgent#dispatchCallback(Object, String, String)}: same
     * parseInputs/GSON logic, but sets {@code ctx.agent = agent} (the Java
     * {@code DuplexReActAgent} passed at register time) so delegation rails
     * that depend on {@code ctx.getAgent()} work on the rust path.
     *
     * <p>Also applies {@code roundContextJson} onto
     * {@link com.openjiuwen.core.duplexagent.DuplexRoundContext} so Java
     * rails see the same background-completion / progress TLS flags the rust
     * react loop bound (task-local → Java ThreadLocal parity).
     *
     * <p>When {@code sessionId} is non-blank, installs a
     * {@link ForwardingAgentSessionApi} so rail {@code writeStream} reaches the
     * live Rust OUTPUT session polled by A2A.
     *
     * @param callback         the Java {@code Consumer<AgentCallbackContext>} registered earlier
     * @param inputsJson       JSON of the EventInputs (ToolCallInputs shape for tool events)
     * @param exceptionMsg     optional exception message (null unless error event)
     * @param agent            the Java agent instance to set as {@code ctx.agent} (may be null)
     * @param roundContextJson optional JSON snapshot of rust round TLS (may be null)
     * @param sessionId        optional rust agent-session id for mid-flight writeStream
     */
    /**
     * Full duplex dispatch including rust {@code ctx.extra} (model_call_id /
     * llm_iteration) so {@code ModelCallLoggingRail} can emit {@code [LLM-INPUT]}
     * with the same correlation keys as pure Java.
     *
     * <p>Returns a JSON side-effect blob so Rust can apply
     * {@code requestForceFinish} / {@code SUPPRESS_TOOL_RESULT} onto the live
     * tool ctx (Java AbilityManager mutates the same object in-process;
     * JNI builds an ephemeral Java ctx that would otherwise be discarded).
     */
    public static String dispatchCallback(CallbackDispatch dispatch, String extraJson) {
        return dispatchCallback(new CallbackDispatch(dispatch.callback(), dispatch.inputsJson(),
                dispatch.exceptionMsg(), dispatch.agent(), dispatch.roundContextJson(),
                dispatch.sessionId(), extraJson, dispatch.contextMessagesJson()));
    }

    /**
     * Full duplex dispatch including the rust transcript snapshot, so
     * {@code ctx.getContext()} is non-null for rails that branch on it.
     *
     * <p>Pure Java sets {@code ctx.setContext(context)} once per invoke
     * (agent-core-java {@code ReActAgent}) and every model/tool rail sees the
     * live {@code ModelContext}. The JNI ctx is rebuilt per dispatch and used to
     * leave {@code context} null, which silently disabled every
     * {@code ctx.getContext() == null} guard — e.g.
     * {@code NaviPoiSelectionRail.afterModelCall}, the producer of the navi
     * {@code input_required} checkpoint. Rust owns the context behind
     * {@code &mut} and cannot lend it over JNI, so it travels as a snapshot in
     * {@code contextMessagesJson} and any rail mutation returns under
     * {@code context_messages} for Rust to apply — same shape as {@code inputs}.
     */
    /** 回调分发入参。 */
    public record CallbackDispatch(Object callback, String inputsJson, String exceptionMsg,
            Object agent, String roundContextJson, String sessionId, String extraJson,
            String contextMessagesJson) {
    }

    /** ABI used by Rust JniCallbackRail, retained alongside the Java record overload. */
    public static String dispatchCallback(Object callback, String inputsJson, String exceptionMsg,
            Object agent, String roundContextJson, String sessionId, String extraJson,
            String contextMessagesJson) {
        return dispatchCallback(new CallbackDispatch(callback, inputsJson, exceptionMsg, agent,
                roundContextJson, sessionId, extraJson, contextMessagesJson));
    }

    public static String dispatchCallback(CallbackDispatch dispatch) {
        Object callback = dispatch.callback();
        String inputsJson = dispatch.inputsJson();
        String exceptionMsg = dispatch.exceptionMsg();
        Object agent = dispatch.agent();
        String roundContextJson = dispatch.roundContextJson();
        String sessionId = dispatch.sessionId();
        String extraJson = dispatch.extraJson();
        String contextMessagesJson = dispatch.contextMessagesJson();
        try {
            applyRoundContext(roundContextJson);
            Object inputs = parseInputs(inputsJson);
            com.openjiuwen.core.session.Session session = null;
            if (sessionId != null && !sessionId.isBlank()) {
                session = new ForwardingAgentSessionApi(sessionId);
            }
            com.openjiuwen.core.context.RailModelContext railContext =
                    buildRailContext(contextMessagesJson, sessionId);
            com.openjiuwen.core.singleagent.rail.AgentCallbackContext ctx =
                    com.openjiuwen.core.singleagent.rail.AgentCallbackContext.builder()
                            .inputs(inputs instanceof com.openjiuwen.core.singleagent.rail.EventInputs
                                    ? (com.openjiuwen.core.singleagent.rail.EventInputs) inputs
                                    : null)
                            .exception(exceptionMsg != null ? new RuntimeException(exceptionMsg) : null)
                            .agent(agent)
                            .session(session)
                            .context(railContext)
                            .extra(parseExtra(extraJson))
                            .build();
            @SuppressWarnings("unchecked")
            java.util.function.Consumer<com.openjiuwen.core.singleagent.rail.AgentCallbackContext> consumer =
                    (java.util.function.Consumer<com.openjiuwen.core.singleagent.rail.AgentCallbackContext>) callback;
            consumer.accept(ctx);
            return serializeRailWriteback(ctx, railContext);
        } catch (IllegalStateException e) {
            // Swallow — a callback failure must never break the Rust react loop
            LOG.error("dispatchCallback error: " + e.getMessage());
            return "{}";
        }
    }

    /**
     * Rehydrate the rust transcript snapshot into a rail-visible context.
     * Returns null when rust sent no snapshot, keeping {@code ctx.getContext()}
     * null exactly as before for callers on the older signatures.
     */
    private static com.openjiuwen.core.context.RailModelContext buildRailContext(
            String contextMessagesJson, String sessionId) {
        if (contextMessagesJson == null
                || contextMessagesJson.isBlank()
                || "null".equals(contextMessagesJson)) {
            throw new IllegalStateException("dispatchCallback() returned no value");
        }
        try {
            java.util.List<com.openjiuwen.core.foundation.llm.schema.BaseMessage> messages =
                    ModelCallInputsHydrator.hydrateMessages(contextMessagesJson, GSON);
            return new com.openjiuwen.core.context.RailModelContext(messages, sessionId, "");
        } catch (IllegalStateException e) {
            LOG.error("JniDuplexReActAgent.buildRailContext failed: " + e.getMessage());
            throw new IllegalStateException("dispatchCallback() returned no value");
        }
    }

    /**
     * Backward-compatible 5-arg entry (no sessionId).
     */
    public static String dispatchCallback(
            Object callback,
            String inputsJson,
            String exceptionMsg,
            Object agent,
            String roundContextJson) {
        return dispatchCallback(new CallbackDispatch(callback, inputsJson, exceptionMsg, agent, roundContextJson, null, null, null));
    }

    /**
     * Backward-compatible 4-arg entry (no round-context / session sync).
     */
    public static String dispatchCallback(
            Object callback, String inputsJson, String exceptionMsg, Object agent) {
        return dispatchCallback(new CallbackDispatch(callback, inputsJson, exceptionMsg, agent, null, null, null, null));
    }

    /**
     * Mirror rust {@code react_round_context} onto Java {@code DuplexRoundContext}.
     * Each dispatch sets flags explicitly (including clearing when false) so a
     * worker thread reused across rounds does not leak stale TLS.
     */
    @SuppressWarnings("unchecked")
    private static void applyRoundContext(String roundContextJson) {
        if (roundContextJson == null || roundContextJson.isBlank() || "null".equals(roundContextJson)) {
            return;
        }
        try {
            Object parsed = BridgeMappers.SNAKE.readValue(roundContextJson, Object.class);
            if (!(parsed instanceof java.util.Map<?, ?> raw)) {
                return;
            }
            @SuppressWarnings("unchecked")
            java.util.Map<String, Object> map = (java.util.Map<String, Object>) raw;
            bindRoundBasics(map);
            bindRoundProgress(map);
        } catch (com.fasterxml.jackson.core.JsonProcessingException | IllegalStateException e) {
            LOG.error("applyRoundContext error: " + e.getMessage());
        }
    }

    /** 绑定轮次基础字段：任务范围、UA 轮次、后台完成轮、stamp、阶段。 */
    private static void bindRoundBasics(java.util.Map<String, Object> map) {
        Object taskId = map.get("task_id");
        com.openjiuwen.core.duplexagent.DuplexRoundContext.bindTaskScope(
                taskId != null ? String.valueOf(taskId) : null);

        Object ua = map.get("ua_turn_seq");
        com.openjiuwen.core.duplexagent.DuplexRoundContext.bindUaTurnSeq(
                ua instanceof Number n ? n.intValue() : -1);

        boolean bg = Boolean.TRUE.equals(map.get("background_completion"))
                || "true".equalsIgnoreCase(String.valueOf(map.get("background_completion")));
        com.openjiuwen.core.duplexagent.DuplexRoundContext.bindBackgroundCompletionRound(bg);

        Object stamp = map.get("stamp_round");
        if (stamp instanceof Number n) {
            com.openjiuwen.core.duplexagent.DuplexRoundContext.setStampRound(n.intValue());
        } else {
            com.openjiuwen.core.duplexagent.DuplexRoundContext.clearStampRound();
        }

        Object stage = map.get("progress_stage");
        com.openjiuwen.core.duplexagent.DuplexRoundContext.bindRemoteDelegationProgressStage(
                stage != null ? String.valueOf(stage) : null);
    }

    /** 绑定远端委派进度与 MCP 异步任务进度载荷。 */
    private static void bindRoundProgress(java.util.Map<String, Object> map) {
        Object progressPayload = map.get("progress_payload");
        if (progressPayload instanceof java.util.Map<?, ?> pm) {
            java.util.Map<String, Object> adapted = new java.util.LinkedHashMap<>();
            pm.forEach((k, v) -> adapted.put(String.valueOf(k), v));
            // fromProgressMap reads `sa_session_id` directly (snake wire contract).
            if (!adapted.containsKey("source_agent") && adapted.get("tool_name") != null) {
                adapted.put("source_agent", adapted.get("tool_name"));
            }
            com.openjiuwen.core.duplexagent.DuplexRoundContext.bindRemoteDelegationProgressPayload(
                    com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload
                            .fromProgressMap(adapted));
        } else {
            com.openjiuwen.core.duplexagent.DuplexRoundContext.bindRemoteDelegationProgressPayload(null);
        }

        Object mcpProgress = map.get("mcp_progress");
        if (mcpProgress instanceof java.util.Map<?, ?> mm) {
            java.util.Map<String, Object> adapted = new java.util.LinkedHashMap<>();
            mm.forEach((k, v) -> adapted.put(String.valueOf(k), v));
            com.openjiuwen.core.duplexagent.DuplexRoundContext.bindMcpAsyncTaskProgressPayload(
                    com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload
                            .fromProgressMap(adapted));
        } else {
            com.openjiuwen.core.duplexagent.DuplexRoundContext.bindMcpAsyncTaskProgressPayload(null);
        }
    }


    /**
     * Parse a JSON inputs blob into a typed Java {@code EventInputs}.
     * Model events carry {@code messages}; tool events carry {@code tool_name}/
     * {@code tool_call}. Always deserializing as {@code ToolCallInputs} made
     * {@code ModelCallLoggingRail} skip {@code [LLM-INPUT]} ({@code instanceof
     * ModelCallInputs} failed).
     */
    private static com.openjiuwen.core.singleagent.rail.EventInputs parseInputs(String inputsJson) {
        if (inputsJson == null || inputsJson.isEmpty() || "null".equals(inputsJson)) {
            throw new IllegalStateException("parseInputs() returned no value");
        }
        try {
            com.google.gson.JsonElement el = com.google.gson.JsonParser.parseString(inputsJson);
            if (el != null && el.isJsonObject()) {
                com.google.gson.JsonObject obj = el.getAsJsonObject();
                if (obj.has("messages")) {
                    com.openjiuwen.core.singleagent.rail.ModelCallInputs mci =
                            GSON.fromJson(inputsJson,
                                    com.openjiuwen.core.singleagent.rail.ModelCallInputs.class);
                    return ModelCallInputsHydrator.hydrate(mci, GSON);
                }
            }
            com.openjiuwen.core.singleagent.rail.ToolCallInputs tci =
                    GSON.fromJson(inputsJson,
                            com.openjiuwen.core.singleagent.rail.ToolCallInputs.class);
            return ToolCallInputsNormalizer.normalize(tci, GSON);
        } catch (IllegalStateException e) {
            // Swallowing used to hide AfterToolCall writeback shape bugs (e.g.
            // tool_msg as a bare string instead of a ToolMessage object).
            LOG.error("JniDuplexReActAgent.parseInputs failed: " + e.getMessage()
                    + " jsonPreview="
                    + (inputsJson.length() > 240 ? inputsJson.substring(0, 240) + "..." : inputsJson));
            throw new IllegalStateException("parseInputs() returned no value");
        }
    }

    @SuppressWarnings("unchecked")
    private static java.util.Map<String, Object> parseExtra(String extraJson) {
        java.util.Map<String, Object> extra = new java.util.HashMap<>();
        if (extraJson == null || extraJson.isBlank() || "null".equals(extraJson)) {
            return extra;
        }
        try {
            Object parsed = GSON.fromJson(extraJson, Object.class);
            if (parsed instanceof java.util.Map<?, ?> raw) {
                raw.forEach((k, v) -> extra.put(String.valueOf(k), v));
            }
        } catch (IllegalStateException e) {
            LOG.error("JniDuplexReActAgent.parseExtra failed: " + e.getMessage());
        }
        return extra;
    }

    /**
     * Capture Java-rail mutations that must land on the live Rust tool /
     * ReactLoop ctx (force-finish + suppress + full EventInputs), matching
     * in-process Java shared-mutable {@code AgentCallbackContext}.
     *
     * <p>{@code inputs} carries ModelCallInputs / ToolCallInputs after the
     * rail ran so mutations like demo {@code AlignCockpitXmlToolCallsRail}
     * rewriting {@code response.toolCalls} sync back into Rust memory.
     */
    private static String serializeRailWriteback(
            com.openjiuwen.core.singleagent.rail.AgentCallbackContext ctx) {
        return serializeRailWriteback(ctx, null);
    }

    private static String serializeRailWriteback(
            com.openjiuwen.core.singleagent.rail.AgentCallbackContext ctx,
            com.openjiuwen.core.context.RailModelContext railContext) {
        java.util.Map<String, Object> out = new java.util.LinkedHashMap<>();
        if (ctx == null) {
            return "{}";
        }
        // Transcript mutations from rails that write through ctx.getContext()
        // (e.g. DemoNaviInputRequiredUtil appending the input_required close
        // assistant, or replacing an enriched ToolMessage in place). Only sent
        // when a rail actually wrote, so an untouched snapshot never overwrites
        // the live rust context.
        if (railContext != null && railContext.isMutated()) {
            out.put("context_messages", railContext.snapshot());
        }
        boolean suppress = ctx.getExtra() != null
                && Boolean.TRUE.equals(ctx.getExtra().get(
                        com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts.SUPPRESS_TOOL_RESULT));
        out.put("suppress_tool_result", suppress);
        java.util.Map<String, Object> extraOut = wireSafeExtra(ctx.getExtra());
        if (!extraOut.isEmpty()) {
            out.put("extra", extraOut);
        }
        if (ctx.hasForceFinishRequest()) {
            com.openjiuwen.core.singleagent.rail.ForceFinishRequest req = ctx.consumeForceFinish();
            out.put("force_finish", req != null ? req.getResult() : null);
        } else {
            out.put("force_finish", null);
        }
        String callId = "";
        if (ctx.getInputs() instanceof com.openjiuwen.core.singleagent.rail.ToolCallInputs tci) {
            if (tci.getToolCall() != null && tci.getToolCall().getId() != null) {
                callId = tci.getToolCall().getId();
            }
            // Mirror Java AbilityManager: rails may replace toolResult / toolMsg
            // (e.g. CmsPoiCaptureRail display + metadata). Push back to Rust.
            out.put("tool_result", tci.getToolResult());
            out.put("tool_msg", tci.getToolMsg());
        }
        out.put("call_id", callId);
        // Full inputs blob (messages/response/tool fields) — always when present.
        out.put("inputs", ctx.getInputs());
        try {
            return GSON.toJson(out);
        } catch (IllegalStateException e) {
            return "{}";
        }
    }

    /**
     * Project {@code ctx.getExtra()} down to the JSON-safe scalars worth sending
     * back to Rust.
     *
     * <p>In-process Java keeps one {@code AgentCallbackContext} alive for the
     * whole invoke, so rails can stash scratch state in {@code extra} and see it
     * again on the next callback. The JNI bridge rebuilds the Java ctx per
     * dispatch and throws it away, so without a writeback those keys are lost —
     * e.g. {@code DaCrossDaFirstRoundPlanRail}'s
     * {@code _da_first_round_plan_emitted} seal, which then re-fires on the
     * settle round and emits a spurious {@code 【da_planned_tools】-} artifact
     * that the Java gold never produces.
     *
     * <p>Only strings/numbers/booleans cross. Live Java objects in {@code extra}
     * ({@code AtomicInteger} stream indexes, emitters, the context engine) are
     * owned by this dispatch and meaningless — or harmful — on the Rust side, so
     * they are dropped rather than serialized into an opaque blob. Rust merges
     * what does cross onto its own ctx, so dropped keys keep their Rust value.
     */
    private static java.util.Map<String, Object> wireSafeExtra(java.util.Map<String, Object> extra) {
        java.util.Map<String, Object> out = new java.util.LinkedHashMap<>();
        if (extra == null || extra.isEmpty()) {
            return out;
        }
        for (java.util.Map.Entry<String, Object> e : extra.entrySet()) {
            Object v = e.getValue();
            if (v instanceof String || v instanceof Boolean || v instanceof Number) {
                out.put(e.getKey(), v);
            }
        }
        return out;
    }

    private static final com.google.gson.Gson GSON =
            new com.google.gson.GsonBuilder()
                    .disableHtmlEscaping()
                    // Rust fire_tool_event serializes ToolCallInputs with snake_case keys
                    // (tool_call/tool_name/tool_args/tool_result/tool_msg); the Java POJO uses
                    // camelCase fields with no @SerializedName. Lower-case-with-underscores
                    // policy binds them correctly so rail callbacks see real values
                    // instead of nulls. Mirrors JniReActAgent.GSON.
                    .setFieldNamingPolicy(com.google.gson.FieldNamingPolicy.LOWER_CASE_WITH_UNDERSCORES)
                    .create();

    // 资源由显式 close()/destroy() 释放；finalize 机制已废弃（JEP 421），不再实现。
}

