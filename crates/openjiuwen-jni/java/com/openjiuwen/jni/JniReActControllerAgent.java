package com.openjiuwen.jni;

/**
 * JNI wrapper for the Rust duplex {@code ReActControllerAgent}.
 *
 * <p>Thin bridge (mirrors {@link JniControllerAgent}): holds a rust agent-id
 * handle in the {@code DUPLEX_REACT_AGENT_REGISTRY} and delegates
 * invoke/stream/configure/getConfig to the rust
 * {@code ReActControllerAgent}. The duplex java
 * {@code ReActControllerAgent} (in {@code com.openjiuwen.core.duplexagent})
 * wraps this bridge so the demo agents (which {@code extends
 * ReActControllerAgent}) run unmodified on the rust-native agent.
 *
 * <p>All I/O is JSON strings. {@code configJson} carries the serde-able
 * {@code ReactRuntimeConfig} fields ({@code react_config}/{@code system_prompt}
 * /processors/history/...); the strategy-object fields (formatters/loader) are
 * {@code Arc<dyn Trait>} (not serde-able) and take rust defaults in
 * {@code nativeCreate} - faithful for agents that don't customise those
 * formatters (NaviAgent); custom-formatter agents (SystemAgent) defer the
 * java-&gt;rust formatter bridge to a later phase.
 */
public class JniReActControllerAgent {

    private String agentId;

    static {
        NativeLibLoader.load();
    }

    public JniReActControllerAgent(String id, String name, String description, String configJson) {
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
     * Destroy the agent - removes it from the registry.
     */
    public native void destroy();

    public String getAgentId() {
        return agentId;
    }

    @Override
    protected void finalize() {
        if (agentId != null) {
            destroy();
        }
    }
}
