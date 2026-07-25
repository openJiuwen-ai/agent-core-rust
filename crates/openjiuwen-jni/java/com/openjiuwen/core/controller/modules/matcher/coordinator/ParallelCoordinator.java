/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.modules.matcher.MatchContext;
import com.openjiuwen.core.controller.modules.matcher.MatcherRegistry;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.concurrent.CancellationException;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/**
 * Coordinates concurrent matcher execution and LLM intent recognition.
 */
public class ParallelCoordinator {

    private final MatcherRunner matcherRunner;
    private final LlmAsyncRunner llmRunner;
    private final TimelineTracker timelineTracker;
    private final ExecutorService coordinatorExecutor;
    private final double llmTimeoutSeconds;

    public ParallelCoordinator(MatcherRegistry registry, ReactLlmRunner.PlanInvoker planInvoker) {
        this(registry, planInvoker, 300.0);
    }

    public ParallelCoordinator(
            MatcherRegistry registry,
            ReactLlmRunner.PlanInvoker planInvoker,
            double llmTimeoutSeconds
    ) {
        this.coordinatorExecutor = CoordinatorExecutors.newDaemonCachedPool("parallel-coordinator");
        this.matcherRunner = new MatcherRunner(registry.getMatchers(), coordinatorExecutor);
        this.llmRunner = new ReactLlmRunner(planInvoker, coordinatorExecutor);
        this.timelineTracker = new TimelineTracker();
        this.llmTimeoutSeconds = llmTimeoutSeconds;
    }

    public TimelineTracker getTimelineTracker() {
        return timelineTracker;
    }

    public CoordinatorResult coordinate(
            String query,
            MatchContext matchContext,
            Event event,
            AgentSessionApi session
    ) {
        CoordinatorResult result = null;
        try {
            result = coordinateInternal(query, matchContext, event, session);
            return result;
        } finally {
            if (result != null && result.isMatcher()) {
                coordinatorExecutor.shutdown();
            } else {
                CoordinatorExecutors.shutdownQuietly(coordinatorExecutor);
            }
        }
    }

    private CoordinatorResult coordinateInternal(
            String query,
            MatchContext matchContext,
            Event event,
            AgentSessionApi session
    ) {
        long startTime = System.currentTimeMillis();
        timelineTracker.record(TimelineTracker.EventKind.LLM_STARTED, "llm", 0, "async invoke started");
        CompletableFuture<LlmPendingResult> llmFuture = llmRunner.callModelOnly(event, session);

        Loggers.CONTROLLER.info(
                "ParallelCoordinator started {} matchers + LLM",
                matcherRunner.getMatcherCount()
        );

        MatcherRunResult matcherResult = matcherRunner.runWithPriorityWait(query, matchContext, timelineTracker);
        long matcherEnd = System.currentTimeMillis();

        if (matcherResult.hasMatch()) {
            llmFuture.cancel(true);
            timelineTracker.record(TimelineTracker.EventKind.LLM_CANCELLED, "llm", 0, "matcher hit");
            timelineTracker.recordMatcherMatched(matcherResult.getMatchedResult());
            timelineTracker.record(
                    TimelineTracker.EventKind.COORDINATOR_DECISION,
                    matcherResult.getMatchedResult().matcherId(),
                    matcherResult.getMatchedResult().priority(),
                    "use matcher result"
            );
            Loggers.CONTROLLER.info(
                    "Matcher {} matched at {}ms, LLM cancelled",
                    matcherResult.getMatchedResult().matcherId(),
                    matcherEnd - startTime
            );
            return CoordinatorResult.fromMatcher(
                    matcherResult.getMatchedResult(),
                    matcherResult.getCompletedResults()
            );
        }

        Loggers.CONTROLLER.info(
                "No matcher matched after {}ms, waiting for LLM",
                matcherEnd - startTime
        );

        try {
            long timeoutMs = Math.max(1, (long) (llmTimeoutSeconds * 1000));
            LlmPendingResult pending = llmFuture.get(timeoutMs, TimeUnit.MILLISECONDS);
            timelineTracker.record(
                    TimelineTracker.EventKind.LLM_COMPLETED,
                    "llm",
                    0,
                    "elapsedMs=" + (System.currentTimeMillis() - startTime)
            );
            timelineTracker.record(
                    TimelineTracker.EventKind.COORDINATOR_DECISION,
                    "llm",
                    0,
                    "use llm fallback"
            );
            return CoordinatorResult.fromLlm(pending, matcherResult.getCompletedResults());
        } catch (TimeoutException e) {
            llmFuture.cancel(true);
            Loggers.CONTROLLER.error("LLM fallback timed out after {}s", llmTimeoutSeconds);
            return CoordinatorResult.error("LLM timed out", matcherResult.getCompletedResults());
        } catch (CancellationException e) {
            Loggers.CONTROLLER.error("LLM future cancelled unexpectedly during fallback");
            return CoordinatorResult.error("LLM cancelled", matcherResult.getCompletedResults());
        } catch (Exception e) {
            Loggers.CONTROLLER.error("LLM fallback failed: {}", e.getMessage());
            return CoordinatorResult.error(e.getMessage(), matcherResult.getCompletedResults());
        }
    }
}
