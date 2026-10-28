/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

/**
 * Final output of a workflow run: the output value plus the terminal state.
 * <p>
 * Mirrors Python's {@code openjiuwen.core.workflow.base.WorkflowOutput} and the
 * Java reference class of the same name. {@code result} is "either a list of
 * chunks or a dictionary" upstream — here it is whatever the engine serialized
 * (a Map for a completed non-streaming run).
 */
public class WorkflowOutput {

    private Object result;
    private WorkflowExecutionState state;

    /**
     * Auto-generated for codecheck compliance.
     */
    public WorkflowOutput() {
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public WorkflowOutput(Object result, WorkflowExecutionState state) {
        this.result = result;
        this.state = state;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public Object getResult() {
        return result;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setResult(Object result) {
        this.result = result;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public WorkflowExecutionState getState() {
        return state;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setState(WorkflowExecutionState state) {
        this.state = state;
    }

    @Override
    public String toString() {
        return "WorkflowOutput{result=" + result + ", state=" + state + "}";
    }
}
