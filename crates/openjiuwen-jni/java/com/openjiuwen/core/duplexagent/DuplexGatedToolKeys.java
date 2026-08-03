/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.schema.GatedToolCallKeys;

import java.util.Map;

/**
 * Public wire keys/helpers for SA↔DA gated toolCall park / resume.
 * <p>
 * Prefer this over {@link GatedToolCallKeys}.
 */
public final class DuplexGatedToolKeys {

    public static final String RESUME_QUERY = GatedToolCallKeys.RESUME_QUERY;
    public static final String RESULT_TYPE_TOOL_CALL_GATED = GatedToolCallKeys.RESULT_TYPE_TOOL_CALL_GATED;
    public static final String OUTPUT_MARKER = GatedToolCallKeys.OUTPUT_MARKER;
    public static final String META_PLANNED_TOOL_CALLS = GatedToolCallKeys.META_PLANNED_TOOL_CALLS;
    public static final String META_GATE_KIND = GatedToolCallKeys.META_GATE_KIND;
    public static final String GATE_KIND_TOOL_CALL = GatedToolCallKeys.GATE_KIND_TOOL_CALL;
    public static final String META_IS_TASK = GatedToolCallKeys.META_IS_TASK;
    public static final String META_PEER_TOOLS = GatedToolCallKeys.META_PEER_TOOLS;
    public static final String META_PARK_TOOLS = GatedToolCallKeys.META_PARK_TOOLS;
    public static final String RELEASE_TIMEOUT_MS_PROPERTY = GatedToolCallKeys.RELEASE_TIMEOUT_MS_PROPERTY;

    private DuplexGatedToolKeys() {
    }

    public static long resolveReleaseTimeoutMs() {
        return GatedToolCallKeys.resolveReleaseTimeoutMs();
    }

    public static boolean isResumeQuery(String query) {
        return GatedToolCallKeys.isResumeQuery(query);
    }

    public static String formatGatedOutput(String summary) {
        return GatedToolCallKeys.formatGatedOutput(summary);
    }

    public static boolean looksLikeGatedOutput(Object output) {
        return GatedToolCallKeys.looksLikeGatedOutput(output);
    }

    public static boolean isTaskTrue(Object isTaskValue) {
        return GatedToolCallKeys.isTaskTrue(isTaskValue);
    }

    public static boolean isGatedResult(Map<?, ?> resultMap) {
        return GatedToolCallKeys.isGatedResult(resultMap);
    }
}
