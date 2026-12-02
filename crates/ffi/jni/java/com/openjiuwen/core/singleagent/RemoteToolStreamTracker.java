/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent;

import java.util.HashMap;
import java.util.Map;

/**
 * Tracks per-tool-call A2A artifact text and emits only unseen suffixes.
 *
 * <p>Supports both incremental {@code artifact_update} parts and erroneous cumulative
 * replays where a later event repeats the full body.</p>
 */
public final class RemoteToolStreamTracker {

    private final Map<String, StringBuilder> buffers = new HashMap<>();

    public String toIncrementalDelta(String toolCallId, String incoming) {
        if (incoming == null || incoming.isEmpty()) {
            return "";
        }
        if (toolCallId == null || toolCallId.isBlank()) {
            return incoming;
        }
        StringBuilder buffer = buffers.computeIfAbsent(toolCallId, ignored -> new StringBuilder());
        return appendIncremental(buffer, incoming);
    }

    /**
     * 把此前未下发过的文本追加到轨道缓冲，并返回需要下发的增量。
     *
     * @param buffer   该 tool call 已累积的文本缓冲
     * @param incoming 本次收到的文本（非 null 且非空）
     * @return 需要下发的增量文本；重复事件或空后缀返回空串
     */
    private static String appendIncremental(StringBuilder buffer, String incoming) {
        String accumulated = buffer.toString();
        String delta = "";
        if (!incoming.equals(accumulated) && !sameVisibleText(incoming, accumulated)) {
            if (!accumulated.isEmpty() && incoming.startsWith(accumulated)) {
                String suffix = incoming.substring(accumulated.length());
                if (!suffix.isEmpty()) {
                    buffer.append(suffix);
                    delta = suffix;
                }
            } else if (accumulated.isEmpty() || !accumulated.endsWith(incoming)) {
                buffer.append(incoming);
                delta = incoming;
            }
        }
        return delta;
    }

    /** Whether incremental text has already been accumulated for {@code streamKey}. */
    public boolean hasAccumulated(String streamKey) {
        if (streamKey == null || streamKey.isBlank()) {
            return false;
        }
        StringBuilder buffer = buffers.get(streamKey);
        // CharSequence.isEmpty() is API 35 on Android; length() == 0 is its body.
        return buffer != null && buffer.length() != 0;
    }

    /** Whether any track has already streamed visible text. */
    public boolean hasAnyAccumulated() {
        for (StringBuilder buffer : buffers.values()) {
            if (buffer != null && buffer.length() != 0) {
                return true;
            }
        }
        return false;
    }

    /**
     * Whether {@code incoming} duplicates text already accumulated on another track
     * (e.g. JSON stream with reply_id followed by plain AGENT_RESULT replay).
     *
     * <p>Whitespace-insensitive: streamed deltas may omit a space that the final
     * completion message still contains (e.g. {@code 5号} vs {@code 5 号}).</p>
     */
    public boolean matchesTextOnOtherTrack(String streamKey, String incoming) {
        if (incoming == null || incoming.isBlank()) {
            return false;
        }
        String trimmed = incoming.trim();
        String normalizedIncoming = normalizeVisibleText(trimmed);
        for (Map.Entry<String, StringBuilder> entry : buffers.entrySet()) {
            if (streamKey != null && streamKey.equals(entry.getKey())) {
                continue;
            }
            if (matchesTrackText(entry.getValue(), trimmed, normalizedIncoming)) {
                return true;
            }
        }
        return false;
    }

    /**
     * 判断另一条轨道已累积的文本是否与本次文本重复。
     *
     * @param trackBuffer        另一条轨道的累积缓冲
     * @param trimmed            本次文本（已去首尾空白）
     * @param normalizedIncoming 本次文本归一化（去空白）后的形式
     * @return 文本相同、可见文本相同或长文本被轨道尾部包含时返回 true
     */
    private static boolean matchesTrackText(StringBuilder trackBuffer, String trimmed,
                                           String normalizedIncoming) {
        String accumulated = trackBuffer.toString().trim();
        boolean matched = false;
        if (!accumulated.isEmpty()) {
            boolean sameText = accumulated.equals(trimmed) || sameVisibleText(accumulated, trimmed);
            boolean tailMatch = trimmed.length() > 8
                    && (accumulated.endsWith(trimmed)
                    || normalizeVisibleText(accumulated).endsWith(normalizedIncoming));
            matched = sameText || tailMatch;
        }
        return matched;
    }

    static boolean sameVisibleText(String left, String right) {
        if (left == null || right == null) {
            return false;
        }
        return normalizeVisibleText(left).equals(normalizeVisibleText(right));
    }

    /** Collapse whitespace so token-boundary spacing differences do not defeat dedup. */
    static String normalizeVisibleText(String text) {
        if (text == null) {
            return "";
        }
        return text.trim().replaceAll("\\s+", "");
    }
}
