/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;

/**
 * Thread-local host React round context shared by orchestration (rust core via the JNI mirror in
 * {@code JniDuplexReActAgent}) and capability rails ({@code delegation}/{@code mcp}).
 * <p>
 * Mirrors rust {@code duplex_round_context.rs} / {@code react_round_context.rs}: the rust react
 * loop binds state, {@code JniDuplexReActAgent.applyRoundContext} mirrors it onto these
 * ThreadLocals on every rail dispatch, and JVM-side demo rails read it.
 * <p>
 * Formerly split between this facade and {@code schema.ReactRoundContext}; merged here so the
 * JVM schema package only carries the cross-JNI interface types. The upstream extension later
 * renamed the class to {@code schema.ReactRoundContext}, so the ThreadLocal state now lives in
 * {@link com.openjiuwen.core.duplexagent.schema.ReactRoundContext} and this facade delegates
 * every accessor there — both class names read/write the same round scope.
 */
public final class DuplexRoundContext {

    public static final String FORCE_FINISH_TA_ASSISTANT =
            com.openjiuwen.core.duplexagent.schema.ReactRoundContext.FORCE_FINISH_TA_ASSISTANT;

    public static final String CONTEXT_ENGINE_EXTRA_KEY =
            com.openjiuwen.core.duplexagent.schema.ReactRoundContext.CONTEXT_ENGINE_EXTRA_KEY;

    private DuplexRoundContext() {
    }

    public static void bindTaskScope(String taskId) {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindTaskScope(taskId);
    }

    public static void bindUaTurnSeq(int uaTurnSeq) {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindUaTurnSeq(uaTurnSeq);
    }

    public static void bindBackgroundCompletionRound(boolean enabled) {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindBackgroundCompletionRound(enabled);
    }

    public static boolean isBackgroundCompletionRound() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.isBackgroundCompletionRound();
    }

    public static void bindRemoteDelegationProgressStage(String stage) {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindRemoteDelegationProgressStage(stage);
    }

    public static String getRemoteDelegationProgressStage() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.getRemoteDelegationProgressStage();
    }

    public static void bindRemoteDelegationProgressPayload(
            com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload payload) {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindRemoteDelegationProgressPayload(payload);
    }

    public static com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload
    getRemoteDelegationProgressPayload() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.getRemoteDelegationProgressPayload();
    }

    /** Stage from bound payload, else thread-local stage string. */
    public static String remoteProgressStage() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.remoteProgressStage();
    }

    public static String remoteProgressMessage() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.remoteProgressMessage();
    }

    public static String remoteProgressMcpTaskId() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.remoteProgressMcpTaskId();
    }

    public static String remoteProgressA2aTaskId() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.remoteProgressA2aTaskId();
    }

    public static String remoteProgressToolName() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.remoteProgressToolName();
    }

    public static void bindMcpAsyncTaskProgressPayload(McpAsyncTaskProgressPayload payload) {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.bindMcpAsyncTaskProgressPayload(payload);
    }

    public static McpAsyncTaskProgressPayload getMcpAsyncTaskProgressPayload() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.getMcpAsyncTaskProgressPayload();
    }

    public static void clearTaskScope() {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.clearTaskScope();
    }

    public static String currentTaskId() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.currentTaskId();
    }

    /** Host react task id for delegation rails. */
    public static String currentHostTaskId() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.currentHostTaskId();
    }

    public static int currentUaTurnSeq() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.currentUaTurnSeq();
    }

    /** Host UA turn sequence for delegation rails. */
    public static int currentHostUaTurnSeq() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.currentHostUaTurnSeq();
    }

    public static Integer stampRoundOrNull() {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.stampRoundOrNull();
    }

    public static void setStampRound(int iteration) {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.setStampRound(iteration);
    }

    public static void clearStampRound() {
        com.openjiuwen.core.duplexagent.schema.ReactRoundContext.clearStampRound();
    }

    public static ContextEngine resolveContextEngine(AgentCallbackContext ctx) {
        return com.openjiuwen.core.duplexagent.schema.ReactRoundContext.resolveContextEngine(ctx);
    }
}
