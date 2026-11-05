package com.openjiuwen.jni;

/**
 * JNI bridge for the Rust {@code Runner} lifecycle + agent execution
 * (steps 3d-3 / 3d-4).
 *
 * <p>The Java {@link com.openjiuwen.core.runner.Runner} facade routes
 * {@code start()} / {@code stop()} / {@code release(sessionId)} (3d-3) and
 * {@code runAgent} / {@code runAgentStreaming} (3d-4) through here so the
 * actual lifecycle flag flips, checkpointer release and agent execution run in
 * Rust on the tokio runtime. The Java side is a thin glue layer (core rule:
 * Rust implements behavior, Java only delegates).
 *
 * <p>Static utility - the native methods take no instance handle (the Rust
 * {@code Runner} is itself a process-global singleton; agent ids resolve
 * against the Rust agent registries).
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad} via
 * {@code register_runner_methods}. Until then they raise
 * {@link UnsatisfiedLinkError}.
 */
public final class JniRunner {

    static {
        NativeLibLoader.load();
    }

    private JniRunner() {
    }

    /**
     * Mark the Rust Runner as started (idempotent flag flip).
     */
    public static native void nativeStart();

    /**
     * Mark the Rust Runner as stopped (idempotent flag flip).
     */
    public static native void nativeStop();

    /**
     * Whether the Rust Runner is currently started.
     */
    public static native boolean nativeIsStarted();

    /**
     * Release a session's checkpointer state (idempotent; unknown session is a no-op).
     *
     * @param sessionId the session id to release (empty -> no-op)
     */
    public static native void nativeRelease(String sessionId);

    /**
     * Set the global runner config on the Rust side (mirrors {@code Runner.setConfig}).
     *
     * <p>The {@code configJson} must use snake_case field names (matching Rust's
     * serde defaults) so the Rust {@code RunnerConfig} deserializes correctly;
     * the Java caller serializes with a SNAKE_CASE naming strategy.
     *
     * @param configJson snake_case JSON of {@link com.openjiuwen.core.runner.RunnerConfig}
     */
    public static native void nativeSetConfig(String configJson);

    /**
     * Run an agent (non-streaming) on the Rust execution sink.
     *
     * <p>The {@code agentId} is resolved against the Rust agent registries
     * (controller-agent registry first, then react-agent registry) and invoked
     * on the tokio runtime. For controller agents the {@code ControllerOutput}
     * is reduced to a {@code {output, result_type}} answer map; for react
     * agents the {@code {output, result_type}} value is returned as-is.
     *
     * @param agentId    the agent card id (registered via JniControllerAgent / JniReActAgent)
     * @param inputsJson JSON inputs (e.g. {@code {"query": "...", "conversation_id": "..."}})
     * @param sessionId  optional session / conversation id (empty or null for a fresh session)
     * @return JSON result string: {@code {"output": "...", "result_type": "answer"}}
     *         on success, or an error object on failure
     */
    public static native String nativeRunAgent(String agentId, String inputsJson, String sessionId);

    /**
     * Run an agent in streaming mode on the Rust execution sink.
     *
     * <p>Collects the stream chunks on the Rust side and returns them as a JSON
     * array string. Each element is a {@code {output, result_type}} answer map
     * (controller) or a {@code {type, payload}} chunk map (react).
     *
     * @param agentId    the agent card id
     * @param inputsJson JSON inputs
     * @param sessionId  optional session id
     * @return JSON array string of chunk objects, or an error object on failure
     */
    public static native String nativeRunAgentStreaming(String agentId, String inputsJson, String sessionId);

    // Android L0、设备档及标准 L1 不暴露工作流 key 生成桥接。
    // ANDROID_PROFILE_BEGIN:workflow
    /**
     * Build the workflow cache key (mirrors {@code Runner.generateWorkflowKey}).
     *
     * @param workflowId      the workflow id (required)
     * @param workflowVersion the workflow version (null/empty -> treated as absent)
     * @return {@code workflowId + "_" + (workflowVersion ?: "")}
     */
    public static native String nativeGenerateWorkflowKey(String workflowId, String workflowVersion);
    // ANDROID_PROFILE_END

    /**
     * Sink a Java tool instance into the Rust {@code Runner::global()} resource
     * manager as a callback tool (2c-β-6 tool dispatch bridge). Called by
     * {@code ResourceMgr.addTool(tool, tag)} after its local registration so
     * the Rust duplex {@code ReactLoop}'s {@code get_tool_from_resource_mgr}
     * can resolve and really execute the instance.
     *
     * @param callback     the Java-side executable (invoked by Rust via JNI)
     * @param toolCardJson JSON card descriptor ({id, name, description, input_params})
     * @param tag          optional owner tag (e.g. agent card id); empty for untagged
     * @return "added_callback_<name>" on success, or an error JSON string
     */
    public static native String nativeAddCallbackTool(JniToolCallback callback, String toolCardJson, String tag);

    // MCP 装配单独注册到设备档及标准 L1/L2/Full 的桥接类，L0 不声明此入口。
    // ANDROID_PROFILE_BEGIN:cockipt_device
    /**
     * Register MCP tool cards as native Rust {@code McpTool} instances sharing
     * the live {@code JniMcpClient} handle (enables rust {@code AsyncMcpTool}).
     *
     * @param clientHandle {@link com.openjiuwen.jni.JniMcpClient#getHandle()}
     * @param toolsJson    snake_case JSON array of {@code McpToolCard}
     * @param tag          optional owner tag (e.g. agent card id)
     * @return {@code "registered_mcp_tools_N"} on success, or error JSON
     */
    public static String nativeRegisterMcpTools(long clientHandle, String toolsJson, String tag) {
        return JniRunnerMcp.nativeRegisterMcpTools(clientHandle, toolsJson, tag);
    }
    // ANDROID_PROFILE_END
}
