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
        String accumulated = buffer.toString();
        if (incoming.equals(accumulated)) {
            return "";
        }
        if (!accumulated.isEmpty() && incoming.startsWith(accumulated)) {
            String suffix = incoming.substring(accumulated.length());
            if (suffix.isEmpty()) {
                return "";
            }
            buffer.append(suffix);
            return suffix;
        }
        if (!accumulated.isEmpty() && accumulated.endsWith(incoming)) {
            return "";
        }
        buffer.append(incoming);
        return incoming;
    }

    /** Whether incremental text has already been accumulated for {@code streamKey}. */
    public boolean hasAccumulated(String streamKey) {
        if (streamKey == null || streamKey.isBlank()) {
            return false;
        }
        StringBuilder buffer = buffers.get(streamKey);
        return buffer != null && !buffer.isEmpty();
    }

    /**
     * Whether {@code incoming} duplicates text already accumulated on another track
     * (e.g. JSON stream with reply_id followed by plain AGENT_RESULT replay).
     */
    public boolean matchesTextOnOtherTrack(String streamKey, String incoming) {
        if (incoming == null || incoming.isBlank()) {
            return false;
        }
        String trimmed = incoming.trim();
        for (Map.Entry<String, StringBuilder> entry : buffers.entrySet()) {
            if (streamKey != null && streamKey.equals(entry.getKey())) {
                continue;
            }
            String accumulated = entry.getValue().toString().trim();
            if (accumulated.isEmpty()) {
                continue;
            }
            if (accumulated.equals(trimmed)) {
                return true;
            }
            if (trimmed.length() > 8 && accumulated.endsWith(trimmed)) {
                return true;
            }
        }
        return false;
    }
}
