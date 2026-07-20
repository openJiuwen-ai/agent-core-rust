/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.controller.modules.matcher.MatchResult;

import java.util.ArrayList;
import java.util.List;

/**
 * Records matcher/LLM coordination timeline events for debugging.
 */
public class TimelineTracker {

    public enum EventKind {
        MATCHER_STARTED,
        MATCHER_COMPLETED,
        MATCHER_MATCHED,
        MATCHER_CANCELLED,
        LLM_STARTED,
        LLM_COMPLETED,
        LLM_CANCELLED,
        COORDINATOR_DECISION
    }

    public record TimelineEvent(
            EventKind kind,
            String matcherId,
            int priority,
            long elapsedMs,
            String detail
    ) {
    }

    private final long startTimeMs;
    private final List<TimelineEvent> events = new ArrayList<>();

    public TimelineTracker() {
        this.startTimeMs = System.currentTimeMillis();
    }

    public void record(EventKind kind, String matcherId, int priority, String detail) {
        events.add(new TimelineEvent(
                kind,
                matcherId,
                priority,
                System.currentTimeMillis() - startTimeMs,
                detail
        ));
    }

    public void recordMatcherCompleted(MatchResult result) {
        record(
                EventKind.MATCHER_COMPLETED,
                result.matcherId(),
                result.priority(),
                "matched=" + result.matched()
        );
    }

    public void recordMatcherMatched(MatchResult result) {
        record(
                EventKind.MATCHER_MATCHED,
                result.matcherId(),
                result.priority(),
                "taskType=" + result.taskType()
        );
    }

    public List<TimelineEvent> getEvents() {
        return List.copyOf(events);
    }

    public long getStartTimeMs() {
        return startTimeMs;
    }
}
