/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.merge;

import com.openjiuwen.jni.JniA2aClient;

import java.util.List;
import java.util.Map;

/**
 * Merges raw A2A SDK transport events into a host result Map.
 *
 * <p>Thin delegation shell: the full merge pipeline — route hints
 * (INPUT_REQUIRED → COMPLETE → failed → cancelled → in-progress), the event
 * walk, build*, the gated tool-call metadata lift, and the final
 * {@code MergedA2aResult.toMap()} normalization — runs in Rust
 * ({@code openjiuwen_core::extension::a2a::client::merge}); this class only
 * forwards the wire-event list across JNI. Mirrors the Java-gold
 * {@code A2aEventResultMerger} entry signature so extension/demo code keeps a
 * stable import.
 *
 * <p>Behavioral reference (upstream Java): empty events return an empty Map;
 * {@code remote_base_url} and similar host-side fields are filled by the
 * caller afterwards.
 */
public final class A2aEventResultMerger {

    private A2aEventResultMerger() {
    }

    /**
     * 唯一入口：把原始 wire 事件列表交给 Rust 合并管道，得到宿主侧结果 Map。
     * 空事件返回空 Map；{@code remote_base_url} 等由调用方后填。
     */
    public static Map<String, Object> merge(List<Map<String, Object>> events) {
        return JniA2aClient.mergeRawEvents(events);
    }
}
