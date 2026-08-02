/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.jni.JniA2aClient;

import java.util.List;
import java.util.Map;

/**
 * Merges raw A2A SDK transport events into a single openJiuwen agent result map.
 *
 * <p><b>Sink status (Chunk H, 2026-08-02):</b> thin shell — the merge logic
 * (artifact-aware path → input-required-only → generic text accumulation →
 * {@code selectResponseEvent} fallback, plus the working delegation-progress
 * filter and the {@code ▶ 调用 …} display-status noise filter) now lives in
 * Rust {@code openjiuwen_core::extension::a2a::transformer::merge_raw_events}
 * and is reached via {@link JniA2aClient#mergeEvents(List)} (native
 * {@code nativeMergeEvents}). The Java side only serializes the raw event
 * wire-maps ({@code {"task"|"message"|"status_update"|"artifact_update"}}) to
 * JSON; Rust returns the merged
 * {@code {output, status, result_type, task_id, sessionId, artifacts, metadata}}
 * map. On any failure an empty map is returned.
 */
public final class A2aEventResultMerger {

    private A2aEventResultMerger() {
    }

    /**
     * Merge a batch of raw A2A wire-map events into a single openjiuwen result
     * map. Delegates to Rust via {@link JniA2aClient#mergeEvents(List)}.
     */
    public static Map<String, Object> merge(List<Map<String, Object>> events) {
        return JniA2aClient.mergeEvents(events);
    }
}
