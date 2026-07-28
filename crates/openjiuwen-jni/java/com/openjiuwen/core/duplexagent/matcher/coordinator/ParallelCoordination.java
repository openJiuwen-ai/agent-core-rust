/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher.coordinator;

import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.matcher.MatcherRegistry;

/**
 * Policy helpers for Matcher + LLM parallel coordination.
 * <p>
 * Per {@code MatcherParallelCoordination} design, LLM fallback is implemented by
 * {@link LlmRunner} / {@link LlmAsyncRunner}, not by registering an {@code LlmMatcher}
 * in {@link MatcherRegistry}.
 */
public final class ParallelCoordination {

    private ParallelCoordination() {
    }

    /**
     * Whether the handler should route through {@link ParallelCoordinator}.
     * Requires the feature flag and at least one registered matcher so Matcher and LLM
     * can actually run in parallel.
     */
    public static boolean isEnabled(ControllerConfig config, MatcherRegistry registry) {
        return DuplexControllerConfigSupport.isParallelCoordinationEnabled(config)
                && registry != null
                && registry.size() > 0;
    }
}
