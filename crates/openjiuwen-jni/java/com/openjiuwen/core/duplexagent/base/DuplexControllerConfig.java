/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.ControllerConfig;

/**
 * Duplex controller configuration: Matcher parallel coordination and routing defaults.
 */
public class DuplexControllerConfig extends ControllerConfig {

    private String defaultTaskType = "default_task_type";
    private boolean enableParallelCoordination;
    private boolean enableImmediateMatcherToolDispatch;
    /** When true, multiple queries may run concurrently within the same session. */
    private boolean allowParallelSessionQueries = true;
    /** When true, User+Assistant pairs commit atomically with turn ordering via {@link com.openjiuwen.core.duplexagent.ua.SessionUaGate}. */
    private boolean enableSessionUaAtomicity;
    /** When true, commit synthetic TA placeholders for remote delegations still in-flight on new user turns. */
    private boolean enableInFlightDelegationPlaceholder;
    /** When true, dispatch a synthetic InputEvent when a placeholder delegation completes in the background. */
    private boolean enableBackgroundCompletionEvent;

    public String getDefaultTaskType() {
        return defaultTaskType;
    }

    public void setDefaultTaskType(String defaultTaskType) {
        if (defaultTaskType == null || defaultTaskType.isBlank()) {
            throw new IllegalArgumentException("defaultTaskType must not be blank");
        }
        this.defaultTaskType = defaultTaskType.strip();
    }

    public boolean isEnableParallelCoordination() {
        return enableParallelCoordination;
    }

    public void setEnableParallelCoordination(boolean enableParallelCoordination) {
        this.enableParallelCoordination = enableParallelCoordination;
    }

    public boolean isEnableImmediateMatcherToolDispatch() {
        return enableImmediateMatcherToolDispatch;
    }

    public void setEnableImmediateMatcherToolDispatch(boolean enableImmediateMatcherToolDispatch) {
        this.enableImmediateMatcherToolDispatch = enableImmediateMatcherToolDispatch;
    }

    public boolean isAllowParallelSessionQueries() {
        return allowParallelSessionQueries;
    }

    public void setAllowParallelSessionQueries(boolean allowParallelSessionQueries) {
        this.allowParallelSessionQueries = allowParallelSessionQueries;
    }

    public boolean isEnableSessionUaAtomicity() {
        return enableSessionUaAtomicity;
    }

    public void setEnableSessionUaAtomicity(boolean enableSessionUaAtomicity) {
        this.enableSessionUaAtomicity = enableSessionUaAtomicity;
    }

    public boolean isEnableInFlightDelegationPlaceholder() {
        return enableInFlightDelegationPlaceholder;
    }

    public void setEnableInFlightDelegationPlaceholder(boolean enableInFlightDelegationPlaceholder) {
        this.enableInFlightDelegationPlaceholder = enableInFlightDelegationPlaceholder;
    }

    public boolean isEnableBackgroundCompletionEvent() {
        return enableBackgroundCompletionEvent;
    }

    public void setEnableBackgroundCompletionEvent(boolean enableBackgroundCompletionEvent) {
        this.enableBackgroundCompletionEvent = enableBackgroundCompletionEvent;
    }
}
