package com.openjiuwen.jni;

/**
 * JNI wrapper for Rust ControllerAgent.
 *
 * Provides a Java interface to create and invoke
 * a ControllerAgent backed by the Rust openjiuwen-core
 * Controller subsystem (TaskManager, EventQueue, TaskScheduler, etc.)
 */
public class JniControllerAgent {

    private String agentId;

    static {
        NativeLibLoader.load();
    }

    public JniControllerAgent(String id, String name, String description, String configJson) {
        this.agentId = nativeCreate(id, name, description, configJson);
    }

    private native String nativeCreate(String id, String name, String description, String configJson);

    /**
     * Invoke the controller agent (non-streaming) with JSON inputs.
     * Returns JSON ControllerOutput result.
     *
     * @param inputsJson JSON with "query" and optional "conversation_id"
     * @param conversationId optional conversation ID (null if none)
     * @return JSON result string
     */
    public native String invoke(String inputsJson, String conversationId);

    /**
     * Stream the controller agent output — returns JSON array of ControllerOutputChunk.
     *
     * @param inputsJson JSON with "query" and optional "conversation_id"
     * @param conversationId optional conversation ID (null if none)
     * @return JSON array of ControllerOutputChunk objects
     */
    public native String stream(String inputsJson, String conversationId);

    /**
     * Get the agent card as JSON: {"id": "...", "name": "...", "description": "..."}
     */
    public native String getCard();

    /**
     * Destroy the agent — removes it from the registry.
     */
    public native void destroy();

    /**
     * Set the event handler for the controller.
     * The handler must implement JniEventHandler interface with 5 methods.
     */
    public native void setEventHandler(JniEventHandler handler);

    /**
     * Register a task executor for a given task type.
     * The executor must implement JniTaskExecutor interface.
     */
    public native void addTaskExecutor(String taskType, JniTaskExecutor executor);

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
