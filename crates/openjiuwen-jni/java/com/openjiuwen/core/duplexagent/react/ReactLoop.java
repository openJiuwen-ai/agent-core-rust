/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.ReactRoundContext;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.duplexagent.ua.NoOpUaCommitListener;
import com.openjiuwen.core.duplexagent.ua.UaCommitListener;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.controller.schema.Event;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Thin-shell ReactLoop: demo subclass hooks + static TLS forwarders only.
 * <p>
 * The invoke/stream engine lives in rust. Java {@link #run} /
 * {@link #runFromPending} / {@link #invokePlanModelOnly} refuse execution.
 */
public class ReactLoop {

    /** Session global flag retained for demo/rails that still read it. */
    public static final String REACT_LLM_OUTPUT_STREAMED = "_react_llm_output_streamed";

    public static final String FORCE_FINISH_TA_ASSISTANT = "force_finish_ta_assistant";

    protected final ReactRuntimeConfig runtimeConfig;
    private volatile boolean sessionUaAtomicityEnabled;
    private volatile UaCommitListener uaCommitListener = new NoOpUaCommitListener();

    public ReactLoop(ReactRuntimeConfig runtimeConfig) {
        this.runtimeConfig = runtimeConfig;
        ReActAgentConfig config = runtimeConfig.getReactConfig();
        if (config.getModelClientConfig() == null) {
            throw new IllegalStateException("model_client_config is required");
        }
    }

    public static void bindTaskScope(String taskId) {
        ReactRoundContext.bindTaskScope(taskId);
    }

    public static void bindUaTurnSeq(int uaTurnSeq) {
        ReactRoundContext.bindUaTurnSeq(uaTurnSeq);
    }

    public static void bindBackgroundCompletionRound(boolean enabled) {
        ReactRoundContext.bindBackgroundCompletionRound(enabled);
    }

    public static boolean isBackgroundCompletionRound() {
        return ReactRoundContext.isBackgroundCompletionRound();
    }

    public static void bindRemoteDelegationProgressStage(String stage) {
        ReactRoundContext.bindRemoteDelegationProgressStage(stage);
    }

    public static String getRemoteDelegationProgressStage() {
        return ReactRoundContext.getRemoteDelegationProgressStage();
    }

    public static void bindRemoteDelegationProgressPayload(RemoteDelegationProgressPayload payload) {
        ReactRoundContext.bindRemoteDelegationProgressPayload(payload);
    }

    public static RemoteDelegationProgressPayload getRemoteDelegationProgressPayload() {
        return ReactRoundContext.getRemoteDelegationProgressPayload();
    }

    public static void bindMcpAsyncTaskProgressPayload(McpAsyncTaskProgressPayload payload) {
        ReactRoundContext.bindMcpAsyncTaskProgressPayload(payload);
    }

    public static McpAsyncTaskProgressPayload getMcpAsyncTaskProgressPayload() {
        return ReactRoundContext.getMcpAsyncTaskProgressPayload();
    }

    public static void clearTaskScope() {
        ReactRoundContext.clearTaskScope();
    }

    static void setStampRoundForTest(int iteration) {
        ReactRoundContext.setStampRound(iteration);
    }

    public void configureUaAtomicity(boolean enabled, UaCommitListener listener) {
        this.sessionUaAtomicityEnabled = enabled;
        this.uaCommitListener = listener != null ? listener : new NoOpUaCommitListener();
    }

    public boolean isSessionUaAtomicityEnabled() {
        return sessionUaAtomicityEnabled;
    }

    public UaCommitListener getUaCommitListener() {
        return uaCommitListener;
    }

    public ReactRuntimeConfig getRuntimeConfig() {
        return runtimeConfig;
    }

    public static ContextEngine resolveContextEngine(AgentCallbackContext ctx) {
        return ReactRoundContext.resolveContextEngine(ctx);
    }

    /**
     * Demo override hook ({@code SystemReactLoop}). Kept for subclass compile;
     * rust invoke does not call this Java method.
     */
    protected List<Object> buildPreviewMessages(
            ModelContext modelContext,
            String deferredQuery,
            AgentCallbackContext ctx) {
        List<Object> previewMessages = new ArrayList<>();
        for (BaseMessage message : buildSystemMessages()) {
            previewMessages.add(message);
        }
        if (modelContext != null) {
            for (BaseMessage message : modelContext.getMessages()) {
                previewMessages.add(message);
            }
        }
        if (deferredQuery != null && !deferredQuery.isBlank()) {
            previewMessages.add(new UserMessage(deferredQuery));
        }
        return previewMessages;
    }

    protected List<Object> buildPreviewMessages(ModelContext modelContext, String deferredQuery) {
        return buildPreviewMessages(modelContext, deferredQuery, null);
    }

    protected List<SystemMessage> buildSystemMessages() {
        List<SystemMessage> messages = new ArrayList<>();
        String prompt = runtimeConfig.getSystemPrompt();
        if (prompt != null && !prompt.isBlank()) {
            messages.add(new SystemMessage(prompt));
        }
        return messages;
    }

    protected void prepareModelContext(
            ModelContext modelContext, AgentSessionApi session, AgentCallbackContext ctx) {
        // stub — rust owns context prep
    }

    protected void addMessagesToContext(ModelContext modelContext, List<? extends BaseMessage> messages) {
        // stub — rust owns context writes
    }

    public Map<String, Object> run(
            Event event,
            AgentSessionApi session,
            ContextEngine contextEngine,
            AbilityManager abilityManager) {
        return refuseEngine("run");
    }

    public Map<String, Object> runFromPending(
            Event event,
            AgentSessionApi session,
            ContextEngine contextEngine,
            AbilityManager abilityManager,
            Object pending) {
        return refuseEngine("runFromPending");
    }

    public Object invokePlanModelOnly(
            Event event,
            AgentSessionApi session,
            ContextEngine contextEngine,
            AbilityManager abilityManager) {
        return refuseEngine("invokePlanModelOnly");
    }

    private static <T> T refuseEngine(String op) {
        Loggers.AGENT.error(
                "[duplex-runtime] runtime=rust op=react_loop.{} refused "
                        + "(Java ReactLoop engine removed; use rust DuplexReActAgent)",
                op);
        throw new UnsupportedOperationException(
                "Java ReactLoop." + op + " removed in thin-shell; rust path required");
    }
}
