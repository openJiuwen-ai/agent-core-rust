/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.ControllerConfig;

/**
 * Reads duplex-specific fields from {@link ControllerConfig} when backed by {@link DuplexControllerConfig}.
 */
public final class DuplexControllerConfigSupport {

    private DuplexControllerConfigSupport() {
    }

    public static DuplexControllerConfig asDuplex(ControllerConfig config) {
        return config instanceof DuplexControllerConfig duplex ? duplex : null;
    }

    public static boolean isParallelCoordinationEnabled(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        return duplex != null && duplex.isEnableParallelCoordination();
    }

    public static boolean isParallelSessionQueriesEnabled(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        return duplex != null && duplex.isAllowParallelSessionQueries();
    }

    public static boolean isImmediateMatcherToolDispatchEnabled(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        return duplex != null && duplex.isEnableImmediateMatcherToolDispatch();
    }

    /**
     * When true, the shared session buffer ({@code default_context_id}) is wrapped with
     * {@link com.openjiuwen.core.context.SessionLockedModelContext}.
     */
    public static boolean isSessionSharedBufferLockEnabled(ControllerConfig config) {
        return isParallelSessionQueriesEnabled(config);
    }

    public static boolean isSessionUaAtomicityEnabled(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        return duplex != null && duplex.isEnableSessionUaAtomicity();
    }

    public static boolean isInFlightDelegationPlaceholderEnabled(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        return duplex != null && duplex.isEnableInFlightDelegationPlaceholder();
    }

    public static boolean isBackgroundCompletionEventEnabled(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        return duplex != null && duplex.isEnableBackgroundCompletionEvent();
    }

    public static String resolveDefaultTaskType(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        if (duplex != null && duplex.getDefaultTaskType() != null && !duplex.getDefaultTaskType().isBlank()) {
            return duplex.getDefaultTaskType();
        }
        return "default_task_type";
    }

    public static boolean isAllowParallelSessionQueries(ControllerConfig config) {
        DuplexControllerConfig duplex = asDuplex(config);
        return duplex == null || duplex.isAllowParallelSessionQueries();
    }
}
