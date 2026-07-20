/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher;

import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.locks.ReentrantReadWriteLock;

/**
 * Registry for {@link TaskMatcher} instances.
 */
public class MatcherRegistry {

    private final ReentrantReadWriteLock lock = new ReentrantReadWriteLock();
    private final List<TaskMatcher> matchers = new ArrayList<>();
    private final Map<String, TaskMatcher> matcherById = new HashMap<>();

    public void registerMatcher(TaskMatcher matcher) {
        if (matcher == null) {
            throw new IllegalArgumentException("matcher is required");
        }
        lock.writeLock().lock();
        try {
            matchers.removeIf(existing -> existing.getMatcherId().equals(matcher.getMatcherId()));
            matchers.add(matcher);
            matcherById.put(matcher.getMatcherId(), matcher);
            sortMatchers();
        } finally {
            lock.writeLock().unlock();
        }
    }

    /**
     * Register a matcher while overriding its priority for ordering.
     */
    public void registerMatcher(TaskMatcher matcher, int priority) {
        registerMatcher(new PriorityOverrideTaskMatcher(matcher, priority));
    }

    public void removeMatcher(String matcherId) {
        if (matcherId == null) {
            return;
        }
        lock.writeLock().lock();
        try {
            matchers.removeIf(matcher -> matcherId.equals(matcher.getMatcherId()));
            matcherById.remove(matcherId);
        } finally {
            lock.writeLock().unlock();
        }
    }

    public void clear() {
        lock.writeLock().lock();
        try {
            matchers.clear();
            matcherById.clear();
        } finally {
            lock.writeLock().unlock();
        }
    }

    public TaskMatcher getMatcherById(String matcherId) {
        lock.readLock().lock();
        try {
            return matcherById.get(matcherId);
        } finally {
            lock.readLock().unlock();
        }
    }

    public List<TaskMatcher> getMatchers() {
        lock.readLock().lock();
        try {
            return List.copyOf(matchers);
        } finally {
            lock.readLock().unlock();
        }
    }

    public int size() {
        lock.readLock().lock();
        try {
            return matchers.size();
        } finally {
            lock.readLock().unlock();
        }
    }

    private void sortMatchers() {
        matchers.sort(Comparator.comparingInt(TaskMatcher::getPriority));
    }

    private static final class PriorityOverrideTaskMatcher implements TaskMatcher {

        private final TaskMatcher delegate;
        private final int priority;

        private PriorityOverrideTaskMatcher(TaskMatcher delegate, int priority) {
            this.delegate = delegate;
            this.priority = priority;
        }

        @Override
        public int getPriority() {
            return priority;
        }

        @Override
        public String getMatcherId() {
            return delegate.getMatcherId();
        }

        @Override
        public MatchResult match(String query, MatchContext context) {
            MatchResult result = delegate.match(query, context);
            if (!result.matched()) {
                return MatchResult.noMatch(delegate.getMatcherId(), priority);
            }
            return new MatchResult(
                    true,
                    result.matcherId(),
                    priority,
                    result.taskType(),
                    result.params(),
                    result.presetAnswer(),
                    result.completeTimeMs()
            );
        }

        @Override
        public List<ToolCall> buildToolCalls(MatchResult result, MatchContext context, Task task) {
            return delegate.buildToolCalls(result, context, task);
        }

        @Override
        public AssistantMessage buildAssistantMessage(List<ToolCall> toolCalls, MatchResult result) {
            return delegate.buildAssistantMessage(toolCalls, result);
        }
    }
}
