package com.openjiuwen.jni;

/**
 * Duplex task-executor JNI surface. Unlike {@link JniTaskExecutor},
 * {@link #executeAbility} receives a rust-serialized {@code Task} snapshot so
 * Java demo executors (e.g. CarControl) can run without a live Java TaskManager
 * that shares the rust task store.
 */
public interface JniDuplexTaskExecutor {

    /**
     * @param taskId    task id
     * @param sessionId session id
     * @param taskJson  serialized rust {@code Task} (inputs/metadata/…)
     * @return JSON array of {@code ControllerOutputChunk}
     */
    String executeAbility(String taskId, String sessionId, String taskJson);

    /** Returns JSON: {@code {"can":bool,"reason":"..."}}. */
    String canPause(String taskId, String sessionId);

    boolean pause(String taskId, String sessionId);

    /** Returns JSON: {@code {"can":bool,"reason":"..."}}. */
    String canCancel(String taskId, String sessionId);

    boolean cancel(String taskId, String sessionId);
}
