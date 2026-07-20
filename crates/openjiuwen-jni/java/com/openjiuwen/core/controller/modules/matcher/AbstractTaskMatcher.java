/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher;

/**
 * Base class for {@link TaskMatcher} implementations with shared identity fields.
 */
public abstract class AbstractTaskMatcher implements TaskMatcher {

    protected final String matcherId;
    protected final int priority;

    protected AbstractTaskMatcher(String matcherId, int priority) {
        if (matcherId == null || matcherId.isBlank()) {
            throw new IllegalArgumentException("matcherId is required");
        }
        this.matcherId = matcherId.strip();
        this.priority = priority;
    }

    @Override
    public int getPriority() {
        return priority;
    }

    @Override
    public String getMatcherId() {
        return matcherId;
    }

    protected MatchResult noMatch() {
        return MatchResult.noMatch(matcherId, priority);
    }
}
