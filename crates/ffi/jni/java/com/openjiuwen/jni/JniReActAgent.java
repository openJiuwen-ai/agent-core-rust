package com.openjiuwen.jni;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * JNI wrapper for Rust ReActAgent.
 *
 * Provides a Java interface to create, configure, and invoke
 * a ReAct (Reasoning + Acting) agent backed by the Rust
 * openjiuwen-core implementation.
 */
public class JniReActAgent {
    private static final Logger LOG = LoggerFactory.getLogger(JniReActAgent.class);
    private final String agentId;
    private final String instanceId;

    static {
        NativeLibLoader.load();
    }

    public JniReActAgent(String id, String name, String description) {
        this.agentId = id;
        this.instanceId = nativeCreate(id, name, description);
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
     * @param inputsJson JSON with "query" and optional "conversation_id"; other fields are passed to registered rails
     * @param conversationId optional conversation ID (null if none)
     * @return JSON result string
     */
    public native String invoke(String inputsJson, String conversationId);

    /**
     * Stream the agent output — returns JSON array of output chunks.
     *
     * @param inputsJson JSON with "query" and optional "conversation_id"; other fields are passed to registered rails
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
     * @param inputsJson JSON with "query" and optional "conversation_id"; other fields are passed to registered rails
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
    /**
     * Register a Java {@code Consumer<AgentCallbackContext>} as a Rust rail.
     *
     * @param eventOrdinal {@code AgentCallbackEvent.ordinal()}
     * @param callback     the Java consumer (kept alive via a JNI GlobalRef)
     * @param priority     higher runs first
     * @return the rail's opaque key (0 when registration failed); pass it to
     *         {@link #unregisterCallback(long)} to remove the rail
     */
    public native long registerCallback(int eventOrdinal, Object callback, int priority);

    /**
     * Remove a rail previously registered via
     * {@link #registerCallback(int, Object, int)}, by its returned key.
     *
     * @param key the value returned by {@code registerCallback}; 0 is ignored
     */
    public native void unregisterCallback(long key);

    /** Wait until asynchronous work submitted by registered rails has completed. */
    public native void waitForRails();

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
     * Remove a tool (by name) from the Rust agent's ability manager.
     * <p>Counterpart of {@link #addTool(String)}; used when a rail carrying the
     * tool is unregistered so the LLM stops seeing it.</p>
     *
     * @param toolName the tool's name (the key used by {@code addTool})
     */
    public native void removeTool(String toolName);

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

    /** Opaque identity for operations scoped to this native agent instance. */
    public String getInstanceId() {
        return instanceId;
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
        dispatchCallback(callback, inputsJson, exceptionMsg, null);
    }

    /**
     * Singleagent dispatch with rust {@code ctx.extra} so Navi
     * {@code ModelCallLoggingRail} can emit {@code [LLM-INPUT]} with
     * {@code model_call_id} / {@code llm_iteration}.
     */
    public static void dispatchCallback(
            Object callback, String inputsJson, String exceptionMsg, String extraJson) {
        dispatchCallbackWithWriteback(
                new CallbackWriteback(callback, inputsJson, exceptionMsg, extraJson, null, null));
    }

    /**
     * Singleagent dispatch that returns the rail's mutations to Rust.
     *
     * <p>Counterpart of {@link JniDuplexReActAgent#dispatchCallback} for the
     * singleagent loop (navi-agent). The void overloads above dropped every
     * rail mutation on the floor: pure Java keeps ONE ctx per invoke and rails
     * mutate the live {@code ToolCallInputs} / {@code ModelContext} in place,
     * but the JNI ctx is rebuilt per dispatch and discarded on return.
     *
     * <p>Concretely, that broke the Context Hub ref chain on the navi side:
     * {@code CmsPoiCaptureRail.afterToolCall} writes {@code contextHubLocalRef}
     * / {@code contextHubInfoPayload} onto the {@code ToolMessage} metadata, and
     * {@code NaviPoiSelectionRail.afterModelCall} reads it back through
     * {@code ctx.getContext()} to raise the {@code input_required} envelope
     * carrying {@code info[].ref_name}. With no writeback the metadata never
     * reached the rust transcript and {@code getContext()} was null, so SA's
     * {@code CmsRemoteRefBindingRail} failed its {@code hasTPrimeInfo} guard and
     * never bound {@code navi_search@1 <- poi_search@1}.
     *
     * @param sessionId            rust session id; non-blank installs a
     *                             {@link ForwardingAgentSessionApi} so rails
     *                             that need {@code ctx.getSession()} (e.g.
     *                             {@code CmsFactScope.require}) work
     * @param contextMessagesJson  live transcript snapshot; null/blank keeps
     *                             {@code ctx.getContext()} null as before
     * @return {@code serializeRailWriteback} JSON for the rust side to apply
     */
    /** 回调分发 + 写回所需的全部入参。 */
    public record CallbackWriteback(Object callback, String inputsJson, String exceptionMsg,
            String extraJson, String sessionId, String contextMessagesJson) {
    }

    /** ABI used by Rust JniCallbackRail, retained alongside the Java record overload. */
    public static String dispatchCallbackWithWriteback(Object callback, String inputsJson,
            String exceptionMsg, String extraJson, String sessionId, String contextMessagesJson) {
        return dispatchCallbackWithWriteback(new CallbackWriteback(callback, inputsJson, exceptionMsg,
                extraJson, sessionId, contextMessagesJson));
    }

    public static String dispatchCallbackWithWriteback(CallbackWriteback request) {
        try {
            Object callback = request.callback();
            String inputsJson = request.inputsJson();
            String exceptionMsg = request.exceptionMsg();
            String extraJson = request.extraJson();
            String sessionId = request.sessionId();
            String contextMessagesJson = request.contextMessagesJson();
            Object inputs = parseInputs(inputsJson);
            com.openjiuwen.core.session.Session session = null;
            if (sessionId != null && !sessionId.isBlank()) {
                // L0/L1 的 ReAct 回调使用本地会话；L2/Full 才具备转接到 Rust Duplex 会话的桥接。
                // ANDROID_PROFILE_BEGIN:l2
                session = new ForwardingAgentSessionApi(sessionId);
                // ANDROID_PROFILE_END
                if (session == null) {
                    session = new com.openjiuwen.core.session.AgentSessionApi(sessionId);
                }
            }
            com.openjiuwen.core.context.RailModelContext railContext =
                    buildRailContext(contextMessagesJson, sessionId);
            com.openjiuwen.core.singleagent.rail.AgentCallbackContext ctx =
                    com.openjiuwen.core.singleagent.rail.AgentCallbackContext.builder()
                            .inputs(inputs instanceof com.openjiuwen.core.singleagent.rail.EventInputs
                                    ? (com.openjiuwen.core.singleagent.rail.EventInputs) inputs
                                    : null)
                            .exception(exceptionMsg != null ? new RuntimeException(exceptionMsg) : null)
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
            LOG.error("dispatchCallbackWithWriteback error: " + e.getMessage());
            return "{}";
        }
    }

    /**
     * Rehydrate the rust transcript snapshot into a rail-visible context.
     * Returns null when rust sent no snapshot, keeping {@code ctx.getContext()}
     * null exactly as before for callers on the void signatures.
     */
    private static com.openjiuwen.core.context.RailModelContext buildRailContext(
            String contextMessagesJson, String sessionId) {
        if (contextMessagesJson == null
                || contextMessagesJson.isBlank()
                || "null".equals(contextMessagesJson)) {
            return null;
        }
        java.util.List<com.openjiuwen.core.foundation.llm.schema.BaseMessage> messages =
                ModelCallInputsHydrator.hydrateMessages(contextMessagesJson, GSON);
        return new com.openjiuwen.core.context.RailModelContext(messages, sessionId, "");
    }

    /**
     * Ship the rail's mutations back to Rust. Same shape as
     * {@code JniDuplexReActAgent.serializeRailWriteback}: transcript writes
     * under {@code context_messages} (only when a rail actually wrote, so an
     * untouched snapshot never clobbers the live rust context), plus
     * force-finish / suppress / tool_result / tool_msg / full inputs.
     */
    private static String serializeRailWriteback(
            com.openjiuwen.core.singleagent.rail.AgentCallbackContext ctx,
            com.openjiuwen.core.context.RailModelContext railContext) {
        if (ctx == null) {
            return "{}";
        }
        java.util.Map<String, Object> out = new java.util.LinkedHashMap<>();
        if (railContext != null && railContext.isMutated()) {
            out.put("context_messages", railContext.snapshot());
        }
        // 后台委派属于 L2；低档位保持普通工具结果写回，不引用 Duplex 专属协议常量。
        boolean suppress = false;
        // ANDROID_PROFILE_BEGIN:l2
        suppress = ctx.getExtra() != null
                && Boolean.TRUE.equals(ctx.getExtra().get(
                        com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts.SUPPRESS_TOOL_RESULT));
        // ANDROID_PROFILE_END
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
            // Rails may replace toolResult / toolMsg (CmsPoiCaptureRail sets the
            // display content AND the Context Hub ref metadata). Push back.
            out.put("tool_result", tci.getToolResult());
            out.put("tool_msg", tci.getToolMsg());
        }
        out.put("call_id", callId);
        out.put("inputs", ctx.getInputs());
         {
            return GSON.toJson(out);
        } 
    }

    /**
     * Project {@code ctx.getExtra()} down to JSON-safe scalars for the rust
     * writeback — same contract as
     * {@code JniDuplexReActAgent.wireSafeExtra}. The JNI bridge rebuilds the
     * Java ctx per dispatch, so rail scratch state kept in {@code extra} needs an
     * explicit round trip to survive; live Java objects are dropped rather than
     * serialized.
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

    /**
     * Parse a JSON inputs blob into typed {@code EventInputs}. Model events
     * carry {@code messages}; tool events carry {@code tool_name}/{@code tool_call}.
     */
    private static com.openjiuwen.core.singleagent.rail.EventInputs parseInputs(String inputsJson) {
        if (inputsJson == null || inputsJson.isEmpty() || "null".equals(inputsJson)) {
            throw new IllegalStateException("parseInputs() returned no value");
        }
         {
            com.google.gson.JsonElement el = com.google.gson.JsonParser.parseString(inputsJson);
            if (el != null && el.isJsonObject() && el.getAsJsonObject().has("messages")) {
                com.openjiuwen.core.singleagent.rail.ModelCallInputs mci =
                        GSON.fromJson(inputsJson,
                                com.openjiuwen.core.singleagent.rail.ModelCallInputs.class);
                return ModelCallInputsHydrator.hydrate(mci, GSON);
            }
            com.openjiuwen.core.singleagent.rail.ToolCallInputs tci =
                    GSON.fromJson(inputsJson,
                            com.openjiuwen.core.singleagent.rail.ToolCallInputs.class);
            return ToolCallInputsNormalizer.normalize(tci, GSON);
        } 
    }

    @SuppressWarnings("unchecked")
    private static java.util.Map<String, Object> parseExtra(String extraJson) {
        java.util.Map<String, Object> extra = new java.util.HashMap<>();
        if (extraJson == null || extraJson.isBlank() || "null".equals(extraJson)) {
            return extra;
        }
         {
            Object parsed = GSON.fromJson(extraJson, Object.class);
            if (parsed instanceof java.util.Map<?, ?> raw) {
                raw.forEach((k, v) -> extra.put(String.valueOf(k), v));
            }
        } 
        return extra;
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

    // 资源由显式 close()/destroy() 释放；finalize 机制已废弃（JEP 421），不再实现。
}
