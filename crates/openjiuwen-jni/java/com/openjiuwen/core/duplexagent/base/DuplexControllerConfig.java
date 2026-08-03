/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.ControllerConfig;

/**
 * Duplex controller configuration: Matcher parallel coordination and routing defaults.
 */
public class DuplexControllerConfig extends ControllerConfig {

    /**
     * Which built-in {@link com.openjiuwen.core.duplexagent.DuplexDelegationRails} bundle
     * {@link com.openjiuwen.core.duplexagent.DuplexReActAgent#configure} should install.
     */
    public enum RailRole {
        /** Do not auto-install host/worker delegation rails. */
        NONE,
        /** SA / host: {@code forHost()}. */
        HOST,
        /** DA / worker: {@code forWorkerUaAtomicity} when session UA is enabled. */
        WORKER
    }

    /**
     * Background-history mode for {@link RailRole#WORKER} (mirrors
     * {@link com.openjiuwen.core.duplexagent.DuplexDelegationRails.WorkerBgHistory}).
     */
    public enum WorkerBgHistoryMode {
        ISOLATED,
        FULL_SESSION,
        SINCE_PLACEHOLDER
    }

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
    /** Built-in duplex rail bundle role; applied on {@code DuplexReActAgent.configure}. */
    private RailRole railRole = RailRole.NONE;
    private WorkerBgHistoryMode workerBgHistoryMode = WorkerBgHistoryMode.ISOLATED;
    /** When true, install {@code DuplexDelegationRails.forMcpInputResp()}. */
    private boolean enableMcpInputResp;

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

    public RailRole getRailRole() {
        return railRole != null ? railRole : RailRole.NONE;
    }

    public void setRailRole(RailRole railRole) {
        this.railRole = railRole != null ? railRole : RailRole.NONE;
    }

    public WorkerBgHistoryMode getWorkerBgHistoryMode() {
        return workerBgHistoryMode != null ? workerBgHistoryMode : WorkerBgHistoryMode.ISOLATED;
    }

    public void setWorkerBgHistoryMode(WorkerBgHistoryMode workerBgHistoryMode) {
        this.workerBgHistoryMode = workerBgHistoryMode != null
                ? workerBgHistoryMode
                : WorkerBgHistoryMode.ISOLATED;
    }

    public boolean isEnableMcpInputResp() {
        return enableMcpInputResp;
    }

    public void setEnableMcpInputResp(boolean enableMcpInputResp) {
        this.enableMcpInputResp = enableMcpInputResp;
    }
}
