/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import com.openjiuwen.jni.JniRunner;

/**
 * Workflow-level helper utilities.
 * <p>
 * Mirrors the reference {@code com.openjiuwen.core.workflow.WorkflowUtils}, with
 * one deliberate difference: the reference concatenates the parts itself
 * ({@code workflowId + "_" + workflowVersion}, so a null version renders as the
 * literal {@code "null"}), while this facade defers to the Rust
 * {@code Runner::generate_workflow_key} — the single source of truth for Python's
 * {@code f"{workflow_id}_{version or ''}"}, where an absent version simply
 * contributes nothing. {@code Runner.generateWorkflowKey} delegates the same way.
 */
public final class WorkflowUtils {

    private WorkflowUtils() {
    }

    /**
     * The versioned workflow key {@code <workflow_id>_<version>}; the version
     * part is empty when absent. Delegates to the Rust
     * {@code Runner::generate_workflow_key} through the {@code JniRunner} bridge,
     * so Rust remains the single source of the key shape.
     *
     * @param workflowId      the workflow id (null is treated as empty)
     * @param workflowVersion the workflow version (null/empty -&gt; absent)
     * @return the versioned key
     */
    public static String generateWorkflowKey(String workflowId, String workflowVersion) {
        return JniRunner.nativeGenerateWorkflowKey(
                workflowId == null ? "" : workflowId,
                workflowVersion);
    }
}
