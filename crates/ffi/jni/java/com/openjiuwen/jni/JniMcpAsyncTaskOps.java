package com.openjiuwen.jni;

/**
 * JNI bridge for rust {@code McpAsyncTaskContext} live-registry ops
 * (cancel / refresh delegation A2A task id).
 */
public final class JniMcpAsyncTaskOps {

    static {
        NativeLibLoader.load();
    }

    private JniMcpAsyncTaskOps() {
    }

    /**
     * Cancel a live MCP async task by server task id.
     *
     * @return {@code true} when a live context was found and cancelled
     */
    public static native boolean cancelTask(String mcpTaskId);

    /**
     * Refresh the delegation A2A task id on a live MCP async context.
     */
    public static native void refreshDelegationA2aTaskId(String mcpTaskId, String a2aTaskId);

    /**
     * Resolve progress payload as notify-map JSON (null when absent).
     */
    public static native String resolveProgressPayloadJson(String mcpTaskId);

    /**
     * Holder cleanup + input_required delivery latch release after A2A settle.
     */
    public static native void afterProgressSettled(String mcpTaskId, String stage);
}
