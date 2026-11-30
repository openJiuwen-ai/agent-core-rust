/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

/**
 * Terminal state of a workflow run.
 * <p>
 * The wire spellings are the engine's SCREAMING ones, so {@link #name()} is the
 * spelling that crosses the JNI boundary
 * ({@code {"state":"COMPLETED","result":...}}).
 * <p>
 * <b>Divergence:</b> {@link #ERROR} mirrors the Python / Java-reference enum
 * member but is never produced by this engine — a failed run raises
 * ({@link Workflow#invoke} throws) rather than answering an {@code ERROR}
 * output. The Rust {@code WorkflowExecutionState} declares it for parity only.
 */
public enum WorkflowExecutionState {

    COMPLETED,
    INPUT_REQUIRED,
    ERROR;

    /**
     * Read the engine's wire spelling.
     *
     * @param wire {@code "COMPLETED"} / {@code "INPUT_REQUIRED"} / {@code "ERROR"},
     *             case-insensitive; null or blank answers null
     * @return the matching state, or null when the spelling is absent
     * @throws IllegalArgumentException when the spelling is present but unknown
     */
    public static WorkflowExecutionState fromWire(Object wire) {
        if (wire == null) {
            throw new IllegalStateException("fromWire() returned no value");
        }
        String text = wire.toString().trim();
        if (text.isEmpty()) {
            throw new IllegalStateException("fromWire() returned no value");
        }
        for (WorkflowExecutionState state : values()) {
            if (state.name().equalsIgnoreCase(text)) {
                return state;
            }
        }
        throw new IllegalArgumentException("unknown workflow execution state \"" + text + "\"");
    }
}
