/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import java.util.Map;

/**
 * Public wire keys/helpers for SA↔DA gated toolCall park / resume.
 * <p>
 * Sole JVM surface for the gated-tool wire contract (constants + helpers). The
 * intermediate {@code schema.GatedToolCallKeys} was absorbed here so the gated
 * cluster has exactly one JVM-facing entry point; values stay aligned with the
 * rust {@code gated.rs::GatedToolCallKeys}.
 */
public final class DuplexGatedToolKeys {

    /** Sticky DA resume query: skip LLM and execute parked APPROVED/WAITING toolCalls. */
    public static final String RESUME_QUERY = "__GATED_TOOL_APPROVE__";

    /** Force-finish / A2A result_type (handled like input_required: non-terminal suspend). */
    public static final String RESULT_TYPE_TOOL_CALL_GATED = "tool_call_gated";

    /**
     * Durable marker embedded in A2A status/artifact text so SA can detect gate even when
     * message metadata is dropped by the wire/SDK.
     */
    public static final String OUTPUT_MARKER = "【tool_call_gated】";

    /** Metadata / result map: JSON array of planned tool calls (prefer JSON string on A2A wire). */
    public static final String META_PLANNED_TOOL_CALLS = "planned_tool_calls";

    public static final String META_GATE_KIND = "gate_kind";
    public static final String GATE_KIND_TOOL_CALL = "tool_call_gated";

    /**
     * SA→DA message / inputs meta: when {@code true}, DA may park toolCalls listed in
     * {@link #META_PARK_TOOLS}; when {@code false} or absent, DA does not park.
     */
    public static final String META_IS_TASK = "is_task";

    /**
     * SA→DA: comma-separated first-round tool names observed from other live DAs (informational).
     */
    public static final String META_PEER_TOOLS = "peer_tools";

    /**
     * SA→DA: comma-separated tool names DA must park if planned (precomputed from SA blacklist).
     */
    public static final String META_PARK_TOOLS = "park_tools";

    /**
     * After non-conflicting tools in a partial-park round finish, ReactLoop waits this long for SA
     * to approve remaining WAITING gated callIds before marking them {@code BACKGROUND}.
     * Override via system property {@code openjiuwen.gated-tool.release-timeout-ms}.
     */
    public static final String RELEASE_TIMEOUT_MS_PROPERTY = "openjiuwen.gated-tool.release-timeout-ms";

    private static final long DEFAULT_RELEASE_TIMEOUT_MS = 5_000L;

    private DuplexGatedToolKeys() {
    }

    public static long resolveReleaseTimeoutMs() {
        String configured = System.getProperty(RELEASE_TIMEOUT_MS_PROPERTY);
        if (configured != null && !configured.isBlank()) {
            try {
                return Math.max(0L, Long.parseLong(configured.trim()));
            } catch (NumberFormatException ignored) {
                // fall through
            }
        }
        return DEFAULT_RELEASE_TIMEOUT_MS;
    }

    public static boolean isResumeQuery(String query) {
        if (query == null || query.isBlank()) {
            return false;
        }
        String trimmed = query.trim();
        return RESUME_QUERY.equals(trimmed) || trimmed.startsWith(RESUME_QUERY);
    }

    public static String formatGatedOutput(String summary) {
        String body = summary != null ? summary.trim() : "";
        if (body.isBlank()) {
            return OUTPUT_MARKER + "等待中控门控批准";
        }
        if (body.contains(OUTPUT_MARKER)) {
            return body;
        }
        return OUTPUT_MARKER + "计划执行工具，等待中控门控批准：" + body;
    }

    public static boolean looksLikeGatedOutput(Object output) {
        if (output == null) {
            return false;
        }
        String text = String.valueOf(output);
        return text.contains(OUTPUT_MARKER)
                || text.contains("等待中控门控批准")
                || text.contains("tool_call_gated");
    }

    /** Park only when SA explicitly set {@code is_task=true}. */
    public static boolean isTaskTrue(Object isTaskValue) {
        if (isTaskValue instanceof Boolean bool) {
            return bool;
        }
        if (isTaskValue == null) {
            return false;
        }
        String text = String.valueOf(isTaskValue).trim();
        return "true".equalsIgnoreCase(text) || "1".equals(text);
    }

    /** Whether a remote tool result (or A2A merged map) represents a gated park suspend. */
    public static boolean isGatedResult(Map<?, ?> resultMap) {
        if (resultMap == null || resultMap.isEmpty()) {
            return false;
        }
        if (isGatedResultType(resultMap.get("result_type"))
                || hasGateKind(resultMap.get("_meta"))
                || hasGateKind(resultMap.get("metadata"))) {
            return true;
        }
        return looksLikeGatedOutput(resultMap.get("output"))
                || looksLikeGatedOutput(resultMap.get("response"));
    }

    /**
     * 判断 {@code result_type} 取值是否就是门控结果类型。
     *
     * @param resultType result_type 原始值，可为 {@code null}
     * @return 与 {@link #RESULT_TYPE_TOOL_CALL_GATED} 忽略大小写（去空白）相等时返回 {@code true}
     */
    private static boolean isGatedResultType(Object resultType) {
        return resultType != null
                && RESULT_TYPE_TOOL_CALL_GATED.equalsIgnoreCase(String.valueOf(resultType).trim());
    }

    private static boolean hasGateKind(Object meta) {
        if (!(meta instanceof Map<?, ?> metaMap)) {
            return false;
        }
        Object kind = metaMap.get(META_GATE_KIND);
        if (kind != null && GATE_KIND_TOOL_CALL.equalsIgnoreCase(String.valueOf(kind))) {
            return true;
        }
        return isGatedResultType(metaMap.get("result_type"));
    }
}