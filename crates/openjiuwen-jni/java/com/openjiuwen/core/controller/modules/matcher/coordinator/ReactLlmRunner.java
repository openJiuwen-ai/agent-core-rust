/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ExecutorService;

/**
 * {@link LlmAsyncRunner} for ReAct / {@code LlmEventHandler} plan generation.
 * <p>
 * Invokes LLM asynchronously without flushing assistant messages into context,
 * mirroring {@link LlmRunner} for the intent-recognition path.
 */
public class ReactLlmRunner implements LlmAsyncRunner {

    /**
     * Produces a pending LLM plan result without mutating conversation context.
     */
    @FunctionalInterface
    public interface PlanInvoker {
        LlmPendingResult invoke(Event event, AgentSessionApi session);
    }

    private final PlanInvoker planInvoker;
    private final ExecutorService executor;
    private final boolean ownsExecutor;

    public ReactLlmRunner(PlanInvoker planInvoker) {
        this(planInvoker, CoordinatorExecutors.newDaemonCachedPool("react-llm"), true);
    }

    public ReactLlmRunner(PlanInvoker planInvoker, ExecutorService executor) {
        this(planInvoker, executor, false);
    }

    private ReactLlmRunner(PlanInvoker planInvoker, ExecutorService executor, boolean ownsExecutor) {
        if (planInvoker == null) {
            throw new IllegalArgumentException("planInvoker is required");
        }
        this.planInvoker = planInvoker;
        this.executor = executor;
        this.ownsExecutor = ownsExecutor;
    }

    public void shutdown() {
        if (ownsExecutor) {
            CoordinatorExecutors.shutdownQuietly(executor);
        }
    }

    @Override
    public CompletableFuture<LlmPendingResult> callModelOnly(Event event, AgentSessionApi session) {
        return CompletableFuture.supplyAsync(() -> {
            try {
                return planInvoker.invoke(event, session);
            } catch (Exception e) {
                throw new CompletionException(e);
            }
        }, executor);
    }
}
