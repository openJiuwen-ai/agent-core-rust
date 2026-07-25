/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.modules.matcher.MatchContext;
import com.openjiuwen.core.controller.modules.matcher.MatchResult;
import com.openjiuwen.core.controller.modules.matcher.TaskMatcher;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.CancellationException;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ExecutorService;

/**
 * Runs matchers concurrently and resolves results by priority.
 */
public class MatcherRunner {

    private final List<TaskMatcher> matchers;
    private final ExecutorService executor;
    private final boolean ownsExecutor;

    public MatcherRunner(List<TaskMatcher> matchers) {
        this(matchers, CoordinatorExecutors.newDaemonCachedPool("matcher-runner"), true);
    }

    public MatcherRunner(List<TaskMatcher> matchers, ExecutorService executor) {
        this(matchers, executor, false);
    }

    private MatcherRunner(List<TaskMatcher> matchers, ExecutorService executor, boolean ownsExecutor) {
        this.matchers = matchers != null ? List.copyOf(matchers) : List.of();
        this.executor = executor;
        this.ownsExecutor = ownsExecutor;
    }

    public void shutdown() {
        if (ownsExecutor) {
            CoordinatorExecutors.shutdownQuietly(executor);
        }
    }

    public int getMatcherCount() {
        return matchers.size();
    }

    /**
     * Run all matchers concurrently, waiting by ascending priority and stopping on first match.
     */
    public MatcherRunResult runWithPriorityWait(String query, MatchContext context) {
        return runWithPriorityWait(query, context, null);
    }

    public MatcherRunResult runWithPriorityWait(String query, MatchContext context, TimelineTracker timelineTracker) {
        if (matchers.isEmpty()) {
            return MatcherRunResult.noMatch(List.of());
        }

        long startTime = System.currentTimeMillis();
        Map<Integer, List<MatcherFuture>> priorityFutures = new TreeMap<>();

        for (TaskMatcher matcher : matchers) {
            int priority = matcher.getPriority();
            if (timelineTracker != null) {
                timelineTracker.record(
                        TimelineTracker.EventKind.MATCHER_STARTED,
                        matcher.getMatcherId(),
                        priority,
                        "async started"
                );
            }
            CompletableFuture<MatchResult> future = CompletableFuture.supplyAsync(
                    () -> executeMatcher(matcher, query, context, startTime, timelineTracker),
                    executor
            );
            priorityFutures.computeIfAbsent(priority, key -> new ArrayList<>())
                    .add(new MatcherFuture(matcher, future));
        }

        Loggers.CONTROLLER.info("MatcherRunner started {} matchers", matchers.size());

        for (Map.Entry<Integer, List<MatcherFuture>> entry : priorityFutures.entrySet()) {
            int priority = entry.getKey();
            List<MatchResult> priorityResults = new ArrayList<>();

            for (MatcherFuture matcherFuture : entry.getValue()) {
                try {
                    priorityResults.add(matcherFuture.future().get());
                } catch (CancellationException e) {
                    if (timelineTracker != null) {
                        timelineTracker.record(
                                TimelineTracker.EventKind.MATCHER_CANCELLED,
                                matcherFuture.matcher().getMatcherId(),
                                priority,
                                "cancelled by higher priority match"
                        );
                    }
                    priorityResults.add(MatchResult.noMatch(
                            matcherFuture.matcher().getMatcherId() + "_cancelled",
                            priority
                    ));
                } catch (Exception e) {
                    Loggers.CONTROLLER.error(
                            "Matcher {} failed at priority {}: {}",
                            matcherFuture.matcher().getMatcherId(),
                            priority,
                            rootMessage(e)
                    );
                    priorityResults.add(MatchResult.noMatch(
                            matcherFuture.matcher().getMatcherId(),
                            priority
                    ));
                }
            }

            for (MatchResult result : priorityResults) {
                if (result.matched()) {
                    cancelLowerPriorityFutures(priorityFutures, priority);
                    List<MatchResult> completed = collectCompletedResults(priorityFutures, priority);
                    Loggers.CONTROLLER.info(
                            "Matcher {} (p={}) matched after {}ms",
                            result.matcherId(),
                            priority,
                            System.currentTimeMillis() - startTime
                    );
                    return MatcherRunResult.matched(result, priorityResults, completed);
                }
            }
        }

        return MatcherRunResult.noMatch(collectCompletedResults(priorityFutures, Integer.MAX_VALUE));
    }

    private MatchResult executeMatcher(
            TaskMatcher matcher,
            String query,
            MatchContext context,
            long globalStartTime,
            TimelineTracker timelineTracker
    ) {
        long matcherStart = System.currentTimeMillis();
        try {
            if (Thread.interrupted()) {
                return MatchResult.noMatch(matcher.getMatcherId() + "_cancelled", matcher.getPriority());
            }
            MatchResult result = matcher.match(query, context);
            if (timelineTracker != null) {
                timelineTracker.recordMatcherCompleted(result);
            }
            Loggers.CONTROLLER.debug(
                    "Matcher {} (p={}) finished in {}ms, matched={}",
                    matcher.getMatcherId(),
                    matcher.getPriority(),
                    System.currentTimeMillis() - matcherStart,
                    result.matched()
            );
            return result;
        } catch (Exception e) {
            Loggers.CONTROLLER.error(
                    "Matcher {} failed after {}ms: {}",
                    matcher.getMatcherId(),
                    System.currentTimeMillis() - matcherStart,
                    e.getMessage()
            );
            return MatchResult.noMatch(matcher.getMatcherId(), matcher.getPriority());
        }
    }

    /**
     * Cancels matcher futures with strictly lower priority than the matched result.
     * Priority values are ascending: smaller number means higher priority, so this
     * cancels all futures whose priority is greater than {@code matchedPriority}.
     */
    private void cancelLowerPriorityFutures(Map<Integer, List<MatcherFuture>> priorityFutures, int matchedPriority) {
        for (Map.Entry<Integer, List<MatcherFuture>> entry : priorityFutures.entrySet()) {
            if (entry.getKey() <= matchedPriority) {
                continue;
            }
            for (MatcherFuture matcherFuture : entry.getValue()) {
                if (!matcherFuture.future().isDone()) {
                    matcherFuture.future().cancel(true);
                }
            }
        }
    }

    private List<MatchResult> collectCompletedResults(
            Map<Integer, List<MatcherFuture>> priorityFutures,
            int upToPriorityInclusive
    ) {
        List<MatchResult> results = new ArrayList<>();
        for (Map.Entry<Integer, List<MatcherFuture>> entry : priorityFutures.entrySet()) {
            if (entry.getKey() > upToPriorityInclusive) {
                continue;
            }
            for (MatcherFuture matcherFuture : entry.getValue()) {
                CompletableFuture<MatchResult> future = matcherFuture.future();
                if (future.isCancelled()) {
                    results.add(MatchResult.noMatch(
                            matcherFuture.matcher().getMatcherId() + "_cancelled",
                            entry.getKey()
                    ));
                    continue;
                }
                if (future.isDone()) {
                    try {
                        results.add(future.get());
                    } catch (Exception ignored) {
                        results.add(MatchResult.noMatch(
                                matcherFuture.matcher().getMatcherId(),
                                entry.getKey()
                        ));
                    }
                }
            }
        }
        return results;
    }

    private static String rootMessage(Exception e) {
        Throwable cause = e instanceof CompletionException && e.getCause() != null ? e.getCause() : e;
        return cause.getMessage();
    }

    private record MatcherFuture(TaskMatcher matcher, CompletableFuture<MatchResult> future) {
    }
}
