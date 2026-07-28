/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import java.util.Map;

/**
 * Application-level DA→SA artifact lifecycle codes carried in artifact / stream
 * {@code metadata.status} (int). Distinct from A2A TaskState ({@code working} /
 * {@code input-required} / {@code completed}).
 * <ul>
 *   <li>1 — assistant planned toolCalls (first-round seal)</li>
 *   <li>2 — tool execution result body (user-visible payload)</li>
 *   <li>3 — tool call started</li>
 *   <li>4 — tool call returned (lifecycle observe)</li>
 *   <li>5 — cross-DA gated park (wait SA sticky approve)</li>
 *   <li>6 — real human input_required (POI pick, confirm, …)</li>
 *   <li>7 — mid-flight progress</li>
 *   <li>8 — terminal answer / complete</li>
 *   <li>9 — error / cancelled</li>
 * </ul>
 */
public final class A2aArtifactStatus {

    /** Artifact / stream metadata key. */
    public static final String META_KEY = "status";

    public static final int PLANNED_TOOLS = 1;
    public static final int TOOL_RESULT = 2;
    public static final int TOOL_CALL_START = 3;
    public static final int TOOL_CALL_DONE = 4;
    public static final int TOOL_CALL_GATED = 5;
    public static final int INPUT_REQUIRED = 6;
    public static final int DELEGATION_PROGRESS = 7;
    public static final int ANSWER_COMPLETE = 8;
    public static final int ERROR_OR_CANCELLED = 9;

    private A2aArtifactStatus() {
    }

    public static void put(Map<String, Object> metadata, int status) {
        if (metadata == null) {
            return;
        }
        metadata.put(META_KEY, status);
    }

    public static Integer read(Map<?, ?> metadata) {
        if (metadata == null || metadata.isEmpty()) {
            return null;
        }
        Object raw = metadata.get(META_KEY);
        if (raw instanceof Number number) {
            return number.intValue();
        }
        if (raw == null) {
            return null;
        }
        try {
            return Integer.parseInt(String.valueOf(raw).trim());
        } catch (NumberFormatException ignored) {
            return null;
        }
    }

    /** True when UI / chat should usually hide this lifecycle noise. */
    public static boolean isLifecycleNoise(int status) {
        return status == PLANNED_TOOLS
                || status == TOOL_CALL_START
                || status == TOOL_CALL_DONE
                || status == TOOL_CALL_GATED
                || status == DELEGATION_PROGRESS;
    }
}
