/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher;

import java.util.Map;

/**
 * Result of a {@link TaskMatcher#match(String, MatchContext)} invocation.
 */
public record MatchResult(
        boolean matched,
        String matcherId,
        int priority,
        String taskType,
        Map<String, Object> params,
        Object presetAnswer,
        long completeTimeMs
) {

    public static MatchResult noMatch(String matcherId, int priority) {
        return new MatchResult(
                false,
                matcherId,
                priority,
                null,
                null,
                null,
                System.currentTimeMillis()
        );
    }

    public static MatchResult matched(
            String matcherId,
            int priority,
            String taskType,
            Map<String, Object> params
    ) {
        return new MatchResult(
                true,
                matcherId,
                priority,
                taskType,
                params,
                null,
                System.currentTimeMillis()
        );
    }

    public static MatchResult qaMatched(String matcherId, int priority, Object presetAnswer) {
        return new MatchResult(
                true,
                matcherId,
                priority,
                "qa_direct",
                null,
                presetAnswer,
                System.currentTimeMillis()
        );
    }
}
