package com.openjiuwen.jni;

/**
 * Interface for Java event handlers invoked by the Rust ControllerAgent.
 *
 * The Controller's event processing loop calls these methods via JNI
 * when events are published to the EventQueue.
 *
 * Input is passed as JSON strings; return value is an optional JSON string
 * (empty string means no return value / None).
 */
public interface JniEventHandler {
    /**
     * Handle an Input event (e.g. user query).
     *
     * @param eventJson JSON string containing the event data
     * @param sessionId session ID string
     * @return JSON string result, or empty string for None
     */
    String handleInput(String eventJson, String sessionId);

    /**
     * Handle a TaskInteraction event.
     */
    String handleTaskInteraction(String eventJson, String sessionId);

    /**
     * Handle a TaskCompletion event.
     */
    String handleTaskCompletion(String eventJson, String sessionId);

    /**
     * Handle a TaskFailed event.
     */
    String handleTaskFailed(String eventJson, String sessionId);

    /**
     * Handle a FollowUp event.
     */
    String handleFollowUp(String eventJson, String sessionId);
}
