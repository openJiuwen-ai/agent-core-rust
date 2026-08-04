package com.openjiuwen.jni;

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
 * {@code DuplexReActAgent} instance passed at register time, which itself
 * {@code implements DuplexHostAgent}). This lets delegation rails
 * ({@code InFlightLocalToolInterruptRail}) reach
 * {@code ctx.getAgent().getDuplexController().getConfig()} on the rust path.
 * The singleagent 3-arg {@link JniReActAgent#dispatchCallback} is untouched —
 * fully isolated.
 */
public class JniDuplexReActAgent {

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
     * passed {@code agent} (a {@code DuplexHostAgent}).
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

    public String getAgentId() {
        return agentId;
    }

    /**
     * Bridge helper invoked from Rust (via JNI) when a registered rail fires.
     * Duplex counterpart of
     * {@link JniReActAgent#dispatchCallback(Object, String, String)}: same
     * parseInputs/GSON logic, but sets {@code ctx.agent = agent} (the Java
     * {@code DuplexReActAgent} passed at register time, a
     * {@code DuplexHostAgent}) so delegation rails that depend on
     * {@code ctx.getAgent()} work on the rust path.
     *
     * <p>Also applies {@code roundContextJson} onto
     * {@link com.openjiuwen.core.duplexagent.schema.ReactRoundContext} so Java
     * rails see the same background-completion / progress TLS flags the rust
     * react loop bound (task-local → Java ThreadLocal parity).
     *
     * @param callback         the Java {@code Consumer<AgentCallbackContext>} registered earlier
     * @param inputsJson       JSON of the EventInputs (ToolCallInputs shape for tool events)
     * @param exceptionMsg     optional exception message (null unless error event)
     * @param agent            the Java agent instance to set as {@code ctx.agent} (may be null)
     * @param roundContextJson optional JSON snapshot of rust round TLS (may be null)
     */
    public static void dispatchCallback(
            Object callback,
            String inputsJson,
            String exceptionMsg,
            Object agent,
            String roundContextJson) {
        try {
            applyRoundContext(roundContextJson);
            Object inputs = parseInputs(inputsJson);
            com.openjiuwen.core.singleagent.rail.AgentCallbackContext ctx =
                    com.openjiuwen.core.singleagent.rail.AgentCallbackContext.builder()
                            .inputs(inputs instanceof com.openjiuwen.core.singleagent.rail.EventInputs
                                    ? (com.openjiuwen.core.singleagent.rail.EventInputs) inputs
                                    : null)
                            .exception(exceptionMsg != null ? new RuntimeException(exceptionMsg) : null)
                            .agent(agent)
                            .build();
            @SuppressWarnings("unchecked")
            java.util.function.Consumer<com.openjiuwen.core.singleagent.rail.AgentCallbackContext> consumer =
                    (java.util.function.Consumer<com.openjiuwen.core.singleagent.rail.AgentCallbackContext>) callback;
            consumer.accept(ctx);
        } catch (Exception e) {
            // Swallow — a callback failure must never break the Rust react loop
            System.err.println("dispatchCallback error: " + e.getMessage());
        }
    }

    /**
     * Backward-compatible 4-arg entry (no round-context sync).
     */
    public static void dispatchCallback(
            Object callback, String inputsJson, String exceptionMsg, Object agent) {
        dispatchCallback(callback, inputsJson, exceptionMsg, agent, null);
    }

    /**
     * Mirror rust {@code react_round_context} onto Java {@code ReactRoundContext}.
     * Each dispatch sets flags explicitly (including clearing when false) so a
     * worker thread reused across rounds does not leak stale TLS.
     */
    @SuppressWarnings("unchecked")
    private static void applyRoundContext(String roundContextJson) {
        if (roundContextJson == null || roundContextJson.isBlank() || "null".equals(roundContextJson)) {
            return;
        }
        try {
            Object parsed = GSON.fromJson(roundContextJson, Object.class);
            if (!(parsed instanceof java.util.Map<?, ?> raw)) {
                return;
            }
            java.util.Map<String, Object> map = (java.util.Map<String, Object>) raw;

            Object taskId = map.get("task_id");
            com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindTaskScope(
                    taskId != null ? String.valueOf(taskId) : null);

            Object ua = map.get("ua_turn_seq");
            if (ua instanceof Number n) {
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindUaTurnSeq(n.intValue());
            } else {
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindUaTurnSeq(-1);
            }

            boolean bg = Boolean.TRUE.equals(map.get("background_completion"))
                    || "true".equalsIgnoreCase(String.valueOf(map.get("background_completion")));
            com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindBackgroundCompletionRound(bg);

            Object stamp = map.get("stamp_round");
            if (stamp instanceof Number n) {
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext.setStampRound(n.intValue());
            } else {
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext.clearStampRound();
            }

            Object stage = map.get("progress_stage");
            com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindRemoteDelegationProgressStage(
                    stage != null ? String.valueOf(stage) : null);

            Object progressPayload = map.get("progress_payload");
            if (progressPayload instanceof java.util.Map<?, ?> pm) {
                java.util.Map<String, Object> adapted = new java.util.LinkedHashMap<>();
                pm.forEach((k, v) -> adapted.put(String.valueOf(k), v));
                if (!adapted.containsKey("sessionId") && adapted.get("sa_session_id") != null) {
                    adapted.put("sessionId", adapted.get("sa_session_id"));
                }
                if (!adapted.containsKey("source_agent") && adapted.get("tool_name") != null) {
                    adapted.put("source_agent", adapted.get("tool_name"));
                }
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindRemoteDelegationProgressPayload(
                        com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload
                                .fromProgressMap(adapted));
            } else {
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext
                        .bindRemoteDelegationProgressPayload(null);
            }

            Object mcpProgress = map.get("mcp_progress");
            if (mcpProgress instanceof java.util.Map<?, ?> mm) {
                java.util.Map<String, Object> adapted = new java.util.LinkedHashMap<>();
                mm.forEach((k, v) -> adapted.put(String.valueOf(k), v));
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindMcpAsyncTaskProgressPayload(
                        com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload
                                .fromProgressMap(adapted));
            } else {
                com.openjiuwen.core.duplexagent.schema.ReactRoundContext
                        .bindMcpAsyncTaskProgressPayload(null);
            }
        } catch (Exception e) {
            System.err.println("applyRoundContext error: " + e.getMessage());
        }
    }

    /**
     * Parse a JSON inputs blob into a Java EventInputs (ToolCallInputs for
     * tool events). Returns null if the JSON is empty/unparseable. Mirrors
     * {@link JniReActAgent#parseInputs}.
     */
    private static com.openjiuwen.core.singleagent.rail.EventInputs parseInputs(String inputsJson) {
        if (inputsJson == null || inputsJson.isEmpty() || inputsJson.equals("null")) {
            return null;
        }
        try {
            return GSON.fromJson(inputsJson,
                    com.openjiuwen.core.singleagent.rail.ToolCallInputs.class);
        } catch (Exception e) {
            return null;
        }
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

    @Override
    protected void finalize() {
        if (agentId != null) {
            destroy();
        }
    }
}

