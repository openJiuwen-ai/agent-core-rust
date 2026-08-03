/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.ReactRoundContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;

/**
 * Public round-context API for application rails. Prefer this over
 * {@link ReactRoundContext} under {@code duplexagent.schema}.
 */
public final class DuplexRoundContext {

    public static final String FORCE_FINISH_TA_ASSISTANT = ReactRoundContext.FORCE_FINISH_TA_ASSISTANT;
    public static final String CONTEXT_ENGINE_EXTRA_KEY = ReactRoundContext.CONTEXT_ENGINE_EXTRA_KEY;

    private DuplexRoundContext() {
    }

    public static void bindTaskScope(String taskId) {
        ReactRoundContext.bindTaskScope(taskId);
    }

    public static void bindBackgroundCompletionRound(boolean enabled) {
        ReactRoundContext.bindBackgroundCompletionRound(enabled);
    }

    public static boolean isBackgroundCompletionRound() {
        return ReactRoundContext.isBackgroundCompletionRound();
    }

    public static void clearTaskScope() {
        ReactRoundContext.clearTaskScope();
    }

    public static String getRemoteDelegationProgressStage() {
        return ReactRoundContext.getRemoteDelegationProgressStage();
    }

    public static String remoteProgressStage() {
        return ReactRoundContext.remoteProgressStage();
    }

    public static String remoteProgressMessage() {
        return ReactRoundContext.remoteProgressMessage();
    }

    public static String remoteProgressMcpTaskId() {
        return ReactRoundContext.remoteProgressMcpTaskId();
    }

    public static String remoteProgressA2aTaskId() {
        return ReactRoundContext.remoteProgressA2aTaskId();
    }

    public static String remoteProgressToolName() {
        return ReactRoundContext.remoteProgressToolName();
    }

    public static McpAsyncTaskProgressPayload getMcpAsyncTaskProgressPayload() {
        return ReactRoundContext.getMcpAsyncTaskProgressPayload();
    }

    public static ContextEngine resolveContextEngine(AgentCallbackContext ctx) {
        return ReactRoundContext.resolveContextEngine(ctx);
    }
}
