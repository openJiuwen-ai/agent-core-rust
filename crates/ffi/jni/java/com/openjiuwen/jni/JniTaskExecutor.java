package com.openjiuwen.jni;

/**
 * Interface for Java task executors invoked by the Rust ControllerAgent's TaskScheduler.
 *
 * Each task type (nav, pc, etc.) implements this interface to define
 * how tasks are executed, paused, and canceled.
 */
public interface JniTaskExecutor {
    /**
     * Execute a task ability. Returns a JSON array of ControllerOutputChunk objects.
     *
     * @param taskId the task ID
     * @param sessionId the session ID
     * @return JSON array of ControllerOutputChunk objects
     */
    String executeAbility(String taskId, String sessionId);

    /**
     * Check if a task can be paused.
     * Returns JSON: {"can": true/false, "reason": "..."}
     */
    String canPause(String taskId, String sessionId);

    /**
     * Pause a task.
     * Returns true if successfully paused.
     */
    boolean pause(String taskId, String sessionId);

    /**
     * Check if a task can be canceled.
     * Returns JSON: {"can": true/false, "reason": "..."}
     */
    String canCancel(String taskId, String sessionId);

    /**
     * Cancel a task.
     * Returns true if successfully canceled.
     */
    boolean cancel(String taskId, String sessionId);
}
