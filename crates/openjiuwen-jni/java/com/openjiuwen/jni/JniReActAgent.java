package com.openjiuwen.jni;

/**
 * JNI wrapper for Rust ReActAgent.
 *
 * Provides a Java interface to create, configure, and invoke
 * a ReAct (Reasoning + Acting) agent backed by the Rust
 * openjiuwen-core implementation.
 */
public class JniReActAgent {

    private String agentId;

    static {
        NativeLibLoader.load();
    }

    public JniReActAgent(String id, String name, String description) {
        this.agentId = nativeCreate(id, name, description);
    }

    private native String nativeCreate(String id, String name, String description);

    /**
     * Configure the agent with a JSON config string.
     * Config format matches ReActAgentConfig fields.
     */
    public native void configure(String configJson);

    /**
     * Invoke the agent (non-streaming) with JSON inputs.
     * Returns JSON result string: {"output": "...", "result_type": "answer|error"}
     *
     * @param inputsJson JSON with "query" and optional "conversation_id"
     * @param conversationId optional conversation ID (null if none)
     * @return JSON result string
     */
    public native String invoke(String inputsJson, String conversationId);

    /**
     * Stream the agent output — returns JSON array of output chunks.
     *
     * @param inputsJson JSON with "query" and optional "conversation_id"
     * @param conversationId optional conversation ID (null if none)
     * @return JSON array of {"type": "...", "payload": {...}} chunks
     */
    public native String stream(String inputsJson, String conversationId);

    /**
     * Stream the agent output via callback — true streaming. Each OutputSchema
     * chunk is delivered to {@code callback.onChunk(type, payloadJson)} as soon
     * as the ReAct loop produces it, rather than collecting all chunks and
     * returning them at once. Returns when the loop completes (or errors).
     *
     * @param inputsJson JSON with "query" and optional "conversation_id"
     * @param conversationId optional conversation ID (null if none)
     * @param callback receiver for each chunk; invoked on a tokio worker thread
     * @return JSON status string ({"result_type":"streamed"}) on success,
     *         error JSON on failure
     */
    public native String streamCb(String inputsJson, String conversationId, JniStreamCallback callback);

    /**
     * Get the agent card as JSON: {"id": "...", "name": "...", "description": "..."}
     */
    public native String getCard();

    /**
     * Register a rail/callback for a specific event.
     *
     * <p>Wraps the Java {@code callback} (a Consumer&lt;AgentCallbackContext&gt;)
     * as a Rust AgentRail and registers it via {@code register_rail}. The Rust
     * react_loop_stream fires the matching event method (before_tool_call /
     * after_tool_call / on_tool_exception) at the tool-call boundaries; the
     * rail then calls back into Java with an AgentCallbackContext built from
     * the Rust side's JSON inputs.</p>
     *
     * @param eventOrdinal  the {@link com.openjiuwen.core.singleagent.rail.AgentCallbackEvent#ordinal()}
     * @param callback      Java Consumer&lt;AgentCallbackContext&gt; (opaque Object — typed loosely
     *                      here so the slim jni package need not depend on the Consumer type at the
     *                      native boundary; the Rust side calls its {@code accept(Object)} method)
     * @param priority      lower runs first (currently unused)
     */
    public native void registerCallback(int eventOrdinal, Object callback, int priority);

    /**
     * Destroy the agent — removes it from the registry.
     */
    public native void destroy();

    /**
     * Add a tool by its card JSON (metadata only, no executable instance).
     *
     * @param toolCardJson JSON with "id", "name", "description", "input_params"
     * @return status string like "added_toolName"
     */
    public native String addTool(String toolCardJson);

    /**
     * Add a callback tool — both metadata AND a Java callable.
     *
     * @param callback Java object implementing JniToolCallback interface
     * @param toolCardJson JSON with "id", "name", "description", "input_params"
     * @return status string like "added_callback_toolName"
     */
    public native String addCallbackTool(JniToolCallback callback, String toolCardJson);

    public String getAgentId() {
        return agentId;
    }

    /**
     * Bridge helper invoked from Rust (via JNI) when a registered rail fires.
     * Builds a Java {@link AgentCallbackContext} from the Rust-provided JSON
     * inputs + exception, then dispatches it to the Java {@code Consumer}.
     *
     * <p>Rust calls this as {@code dispatchCallback(callback, inputsJson, exceptionMsg)}.
     * The {@code inputsJson} is a serialized ToolCallInputs (for tool events);
     * we parse it into a Java ToolCallInputs so jiuwen_sa_java's lambdas can
     * pattern-match {@code ctx.getInputs() instanceof ToolCallInputs}.</p>
     *
     * @param callback     the Java Consumer&lt;AgentCallbackContext&gt; registered earlier
     * @param inputsJson   JSON of the EventInputs (ToolCallInputs shape for tool events)
     * @param exceptionMsg optional exception message (null unless error event)
     */
    public static void dispatchCallback(Object callback, String inputsJson, String exceptionMsg) {
        try {
            Object inputs = parseInputs(inputsJson);
            com.openjiuwen.core.singleagent.rail.AgentCallbackContext ctx =
                    com.openjiuwen.core.singleagent.rail.AgentCallbackContext.builder()
                            .inputs(inputs instanceof com.openjiuwen.core.singleagent.rail.EventInputs
                                    ? (com.openjiuwen.core.singleagent.rail.EventInputs) inputs
                                    : null)
                            .exception(exceptionMsg != null ? new RuntimeException(exceptionMsg) : null)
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
     * Parse a JSON inputs blob into a Java EventInputs (ToolCallInputs for
     * tool events). Returns null if the JSON is empty/unparseable.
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
                    // policy binds them correctly so rail callbacks (if used) see real values
                    // instead of nulls. (Currently tool SSE goes through the chunk path, but
                    // this keeps the rail path correct too.)
                    .setFieldNamingPolicy(com.google.gson.FieldNamingPolicy.LOWER_CASE_WITH_UNDERSCORES)
                    .create();

    @Override
    protected void finalize() {
        if (agentId != null) {
            destroy();
        }
    }
}
