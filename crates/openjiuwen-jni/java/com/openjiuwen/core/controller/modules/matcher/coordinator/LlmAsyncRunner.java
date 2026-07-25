/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.concurrent.CompletableFuture;

/**
 * Abstraction for async LLM invocation used by {@link ParallelCoordinator}.
 */
@FunctionalInterface
public interface LlmAsyncRunner {

    CompletableFuture<LlmPendingResult> callModelOnly(Event event, AgentSessionApi session);
}
