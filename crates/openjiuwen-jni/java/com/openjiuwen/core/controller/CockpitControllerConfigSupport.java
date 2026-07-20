/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller;

/**
 * Reads cockpit-specific fields from {@link ControllerConfig} when backed by {@link CockpitControllerConfig}.
 */
public final class CockpitControllerConfigSupport {

    private CockpitControllerConfigSupport() {
    }

    public static CockpitControllerConfig asCockpit(ControllerConfig config) {
        return config instanceof CockpitControllerConfig cockpit ? cockpit : null;
    }

    public static boolean isParallelCoordinationEnabled(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        return cockpit != null && cockpit.isEnableParallelCoordination();
    }

    public static boolean isParallelSessionQueriesEnabled(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        return cockpit != null && cockpit.isAllowParallelSessionQueries();
    }

    public static boolean isImmediateMatcherToolDispatchEnabled(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        return cockpit != null && cockpit.isEnableImmediateMatcherToolDispatch();
    }

    /**
     * When true, the shared session buffer ({@code default_context_id}) is wrapped with
     * {@link com.openjiuwen.core.context.SessionLockedModelContext}.
     */
    public static boolean isSessionSharedBufferLockEnabled(ControllerConfig config) {
        return isParallelSessionQueriesEnabled(config);
    }

    public static boolean isSessionUaAtomicityEnabled(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        return cockpit != null && cockpit.isEnableSessionUaAtomicity();
    }

    public static boolean isInFlightDelegationPlaceholderEnabled(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        return cockpit != null && cockpit.isEnableInFlightDelegationPlaceholder();
    }

    public static boolean isBackgroundCompletionEventEnabled(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        return cockpit != null && cockpit.isEnableBackgroundCompletionEvent();
    }

    public static String resolveDefaultTaskType(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        if (cockpit != null && cockpit.getDefaultTaskType() != null && !cockpit.getDefaultTaskType().isBlank()) {
            return cockpit.getDefaultTaskType();
        }
        return "default_task_type";
    }

    public static boolean isAllowParallelSessionQueries(ControllerConfig config) {
        CockpitControllerConfig cockpit = asCockpit(config);
        return cockpit == null || cockpit.isAllowParallelSessionQueries();
    }
}
