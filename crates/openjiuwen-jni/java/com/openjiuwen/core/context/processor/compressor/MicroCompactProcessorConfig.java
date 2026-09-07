/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context.processor.compressor;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

import java.util.List;

/**
 * Configuration for the {@code MicroCompactProcessor} ContextProcessor.
 * <p>
 * Data-only mirror of {@code openjiuwen_src}'s
 * {@code com.openjiuwen.core.context.processor.compressor.MicroCompactProcessorConfig}.
 * The behavioral {@code MicroCompactProcessor} lives in Rust
 * ({@code context_engine/processor/compressor/micro_compact.rs}) and is
 * registered under the type name {@code "MicroCompactProcessor"}; this class
 * only carries the config across the JNI bridge — the duplex agent serializes
 * {@code contextProcessors} specs with the shared SNAKE_CASE bridge mapper, so
 * the camelCase fields here arrive as {@code trigger_threshold} /
 * {@code compactable_tool_names} / {@code keep_recent_per_tool} /
 * {@code cleared_marker}, matching the Rust
 * {@code MicroCompactProcessorConfig} deserialization contract.
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class MicroCompactProcessorConfig {
    @Builder.Default
    private int triggerThreshold = 5;

    @Builder.Default
    private List<String> compactableToolNames = List.of("grep", "glob", "read_file", "web_search", "web_fetch");

    @Builder.Default
    private int keepRecentPerTool = 15;

    @Builder.Default
    private String clearedMarker = "[Old tool result content cleared]";

    /**
     * Auto-generated for codecheck compliance.
     */
    public void validate() {
        if (triggerThreshold <= 0) {
            throw new IllegalArgumentException("triggerThreshold must be > 0, got " + triggerThreshold);
        }
        if (keepRecentPerTool < 0) {
            throw new IllegalArgumentException("keepRecentPerTool must be >= 0, got " + keepRecentPerTool);
        }
    }
}
