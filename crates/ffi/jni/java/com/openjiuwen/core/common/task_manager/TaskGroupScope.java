/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.task_manager;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.Duration;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.UUID;

/**
 * Scope object for current task-group context.
 * Matches Python's async with manager.task_group() behavior:
 * exceptions from tasks are absorbed on scope exit, allowing
 * post-scope status assertions.
 *
 * <p><b>Rust-sink state (agent-core-rust 0.1.12):</b> only {@link TaskContext}
 * is consumed by the duplex layer (specifically
 * {@code TaskContext.getCurrentTaskId()}). The full {@code TaskManager} /
 * {@code TaskRegistry} / {@code TaskStatus} chain is not yet sunk
 * (independent proposal; no duplex consumer). To keep this class compilable
 * without dragging in that chain, {@code owner} is typed {@link Object} and
 * the {@code owner}-driven methods ({@link #failAfter}, {@link #close}'s
 * wait/cancel) are no-op stubs. This diverges from agent-core-java's runtime
 * behavior, but those paths are unreachable from the duplex consumer that
 * pulls {@code TaskContext} in (it only reads the current task id).
 */
public final class TaskGroupScope implements AutoCloseable {
    private static final Logger log = LoggerFactory.getLogger(TaskGroupScope.class);
    private final String name;
    private final TaskContext.Token token;
    private final Object owner;
    private final List<Exception> suppressedErrors = new ArrayList<>();

    TaskGroupScope(Object owner, String name) {
        this.owner = owner;
        this.name = name != null && !name.isBlank() ? name : "task_group_" + UUID.randomUUID();
        this.token = TaskContext.setTaskGroup(this);
    }

    public String getName() {
        return name;
    }

    public List<Exception> getErrors() {
        return Collections.unmodifiableList(suppressedErrors);
    }

    /**
     * Mirrors Python's {@code anyio.fail_after()}: cancels all tasks in this group after
     * the given timeout if they have not completed.
     *
     * @param timeout the maximum time to allow before cancellation
     * @return this scope, for fluent chaining
     */
    public TaskGroupScope failAfter(Duration timeout) {
        // Rust-sink stub: owner is an opaque Object (TaskManager not sunk).
        // The duplex consumer only reads TaskContext.getCurrentTaskId(); this
        // timeout-driven path is unreachable from it.
        log.debug("TaskGroupScope '{}': failAfter stub (timeout={}ms) - TaskManager not sunk",
                name, timeout.toMillis());
        return this;
    }

    @Override
    public void close() throws Exception {
        try {
            // Rust-sink stub: owner.waitGroup(name, false) elided (TaskManager not sunk).
            log.debug("TaskGroupScope '{}': close stub - TaskManager not sunk", name);
        } catch (IllegalStateException e) {
            suppressedErrors.add(e);
            log.debug("TaskGroupScope '{}' absorbed exception on close: {}", name, e.getMessage());
        } finally {
            TaskContext.resetTaskGroup(token);
        }
    }
}
