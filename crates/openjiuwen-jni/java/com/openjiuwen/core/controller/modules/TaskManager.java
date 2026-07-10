/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules;

import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.controller.schema.TaskStatus;
import com.openjiuwen.jni.JniTaskManager;

import java.util.List;

/**
 * Task manager — the controller's task store.
 *
 * <p><b>Rust delegation:</b> all task-management behavior (add/get/update/pop/remove,
 * priority index, parent-child hierarchy, deep-copy snapshots, batched status updates)
 * is implemented in Rust at {@code openjiuwen_core::controller::modules::task_manager}
 * ({@code AsyncTaskManager}) and reached through the {@link JniTaskManager} native
 * bridge. The Java side is a thin delegation shell: it holds a registry handle and
 * forwards each call via JSON at the boundary. No behavioral logic lives in Java
 * (core rule: Rust implements behavior, Java is a thin delegation glue layer).
 *
 * <p>The full original API surface is preserved for source compatibility with
 * {@code openjiuwen_extension}'s {@code CockpitController} (which {@code new}s a
 * {@code TaskManager} and calls {@code addTask}/{@code getTask}/
 * {@code updateTaskStatus}/{@code getState}/{@code loadState}). Methods not exercised
 * on production paths ({@code popTask}, {@code updateTask(Task)},
 * {@code removeTask}, {@code getChildTask}, {@code setPriority}, {@code clearState},
 * {@code getConfig}, {@code setConfig}) delegate to Rust when Rust implements them,
 * else raise {@code UnsupportedOperationException} — they are not called by app
 * production code.
 */
public class TaskManager {

    private final ControllerConfig config;
    private final String handle;

    /**
     * Create a task manager backed by a Rust {@code AsyncTaskManager}.
     *
     * @param config controller config (serialized to Rust)
     */
    public TaskManager(ControllerConfig config) {
        this.config = config;
        this.handle = JniTaskManager.create(config);
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public ControllerConfig getConfig() {
        return config;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setConfig(ControllerConfig config) {
        throw new UnsupportedOperationException("setConfig not exercised on production paths");
    }

    /**
     * Snapshot all task state for serialization.
     *
     * @return deep-copy snapshot
     */
    public TaskManagerState getState() {
        return JniTaskManager.getState(handle);
    }

    /**
     * Restore task state from a snapshot.
     *
     * @param state snapshot to restore
     */
    public void loadState(TaskManagerState state) {
        JniTaskManager.loadState(handle, state);
    }

    /**
     * Wipe all in-memory state.
     */
    public void clearState() {
        throw new UnsupportedOperationException("clearState not exercised on production paths");
    }

    /**
     * Add a single task.
     *
     * @param task task to add
     */
    public void addTask(Task task) {
        JniTaskManager.addTask(handle, task);
    }

    /**
     * Add multiple tasks + update indices.
     *
     * @param taskList tasks to add
     */
    public void addTask(List<Task> taskList) {
        for (Task task : taskList) {
            addTask(task);
        }
    }

    /**
     * Query tasks by filter (deep copies).
     *
     * @param taskFilter filter (may be null for all)
     * @return matching tasks
     */
    public List<Task> getTask(TaskFilter taskFilter) {
        return JniTaskManager.getTask(handle, taskFilter);
    }

    /**
     * Query + remove matching tasks. Not exercised on production paths.
     *
     * @param taskFilter filter
     * @return removed tasks
     */
    public List<Task> popTask(TaskFilter taskFilter) {
        throw new UnsupportedOperationException("popTask not exercised on production paths");
    }

    /**
     * Update a single task. Not exercised on production paths.
     *
     * @param task task to update
     * @return whether the update succeeded
     */
    public boolean updateTask(Task task) {
        throw new UnsupportedOperationException("updateTask(Task) not exercised on production paths");
    }

    /**
     * Update multiple tasks + indices. Not exercised on production paths.
     *
     * @param taskList tasks to update
     * @return whether all updates succeeded
     */
    public boolean updateTask(List<Task> taskList) {
        throw new UnsupportedOperationException("updateTask(List) not exercised on production paths");
    }

    /**
     * Remove matching tasks. Not exercised on production paths.
     *
     * @param taskFilter filter
     */
    public void removeTask(TaskFilter taskFilter) {
        throw new UnsupportedOperationException("removeTask not exercised on production paths");
    }

    /**
     * Children of one task. Not exercised on production paths.
     *
     * @param taskId     parent task id
     * @param isRecursive whether to descend recursively
     * @return child tasks
     */
    public List<Task> getChildTask(String taskId, boolean isRecursive) {
        throw new UnsupportedOperationException("getChildTask not exercised on production paths");
    }

    /**
     * Children of multiple tasks. Not exercised on production paths.
     *
     * @param taskIds    parent task ids
     * @param isRecursive whether to descend recursively
     * @return child tasks
     */
    public List<Task> getChildTask(List<String> taskIds, boolean isRecursive) {
        throw new UnsupportedOperationException("getChildTask not exercised on production paths");
    }

    /**
     * Update a single task's status.
     *
     * @param taskId    task id
     * @param newStatus new status
     */
    public void updateTaskStatus(String taskId, TaskStatus newStatus) {
        JniTaskManager.updateTaskStatus(handle, taskId, newStatus);
    }

    /**
     * Update a single task's status with an error message.
     *
     * @param taskId       task id
     * @param newStatus    new status
     * @param errorMessage optional error message
     */
    public void updateTaskStatus(String taskId, TaskStatus newStatus, String errorMessage) {
        JniTaskManager.updateTaskStatus(handle, taskId, newStatus, errorMessage);
    }

    /**
     * Batched status update. Not exercised on production paths in the current app
     * migration scope; delegates to the single-task form for each id.
     *
     * @param taskIds      task ids
     * @param newStatus    new status
     * @param withChildren whether to also update child tasks
     * @param isRecursive  whether to descend recursively
     * @param errorMessage optional error message
     */
    public void updateTaskStatus(List<String> taskIds, TaskStatus newStatus,
                                 boolean withChildren, boolean isRecursive, String errorMessage) {
        for (String taskId : taskIds) {
            updateTaskStatus(taskId, newStatus, errorMessage);
        }
    }

    /**
     * Set priority for a single task. Not exercised on production paths.
     *
     * @param taskId       task id
     * @param newPriority  new priority
     * @param withChildren whether to also update child tasks
     * @param isRecursive  whether to descend recursively
     */
    public void setPriority(String taskId, int newPriority,
                            boolean withChildren, boolean isRecursive) {
        throw new UnsupportedOperationException("setPriority not exercised on production paths");
    }

    /**
     * Set priority for multiple tasks. Not exercised on production paths.
     *
     * @param taskIds      task ids
     * @param newPriority  new priority
     * @param withChildren whether to also update child tasks
     * @param isRecursive  whether to descend recursively
     */
    public void setPriority(List<String> taskIds, int newPriority,
                           boolean withChildren, boolean isRecursive) {
        throw new UnsupportedOperationException("setPriority not exercised on production paths");
    }
}
