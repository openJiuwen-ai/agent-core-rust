/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;

/**
 * Thread-local host React round context shared by orchestration ({@code react}) and capability
 * rails ({@code delegation}/{@code mcp}) without a compile-time cycle.
 * <p>
 * Data-view mirror of {@code openjiuwen_extension}'s
 * {@code com.openjiuwen.core.duplexagent.schema.ReactRoundContext}. In the
 * rust-sink architecture the orchestration bind/clear points live in the Rust
 * react loop; this wrapper-side thread-local exists so Java rails and demo
 * code can bind/read round-scoped state on the Java dispatch path (e.g.
 * {@code ctx.fire} in tests, rail helpers reading the bound payloads).
 */
public final class ReactRoundContext {

    public static final String CONTEXT_ENGINE_EXTRA_KEY = "_react_context_engine";

    private static final ThreadLocal<String> CURRENT_TASK_ID = new ThreadLocal<>();
    private static final ThreadLocal<Integer> CURRENT_STAMP_ROUND = new ThreadLocal<>();
    private static final ThreadLocal<Integer> CURRENT_UA_TURN_SEQ = new ThreadLocal<>();
    private static final ThreadLocal<Boolean> CURRENT_BACKGROUND_COMPLETION_ROUND = new ThreadLocal<>();
    private static final ThreadLocal<String> CURRENT_REMOTE_DELEGATION_PROGRESS_STAGE = new ThreadLocal<>();
    private static final ThreadLocal<RemoteDelegationProgressPayload> CURRENT_REMOTE_DELEGATION_PROGRESS_PAYLOAD =
            new ThreadLocal<>();
    private static final ThreadLocal<McpAsyncTaskProgressPayload> CURRENT_MCP_ASYNC_TASK_PROGRESS_PAYLOAD =
            new ThreadLocal<>();

    private static final ThreadLocal<Boolean> CURRENT_MERGE_SHARED_SESSION_HISTORY = new ThreadLocal<>();

    private ReactRoundContext() {
    }

    public static void bindMergeSharedSessionHistory(boolean enabled) {
        if (enabled) {
            CURRENT_MERGE_SHARED_SESSION_HISTORY.set(Boolean.TRUE);
        } else {
            CURRENT_MERGE_SHARED_SESSION_HISTORY.set(Boolean.FALSE);
        }
    }

    /**
     * Whether {@code com.openjiuwen.core.duplexagent.react.BackgroundHistoryRail} should merge
     * the shared session buffer for this background round. Speak-only MCP progress rounds
     * ({@code working} / {@code input_required}) bind {@code false}; MCP terminal
     * {@code continue_react} binds {@code true}.
     */
    public static boolean shouldMergeSharedSessionHistory() {
        return Boolean.TRUE.equals(CURRENT_MERGE_SHARED_SESSION_HISTORY.get());
    }

    public static void bindTaskScope(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            CURRENT_TASK_ID.remove();
        } else {
            CURRENT_TASK_ID.set(taskId);
        }
        CURRENT_STAMP_ROUND.remove();
    }

    public static void bindUaTurnSeq(int uaTurnSeq) {
        if (uaTurnSeq >= 0) {
            CURRENT_UA_TURN_SEQ.set(uaTurnSeq);
        } else {
            CURRENT_UA_TURN_SEQ.remove();
        }
    }

    public static void bindBackgroundCompletionRound(boolean enabled) {
        if (enabled) {
            CURRENT_BACKGROUND_COMPLETION_ROUND.set(Boolean.TRUE);
        } else {
            CURRENT_BACKGROUND_COMPLETION_ROUND.remove();
        }
    }

    public static boolean isBackgroundCompletionRound() {
        return Boolean.TRUE.equals(CURRENT_BACKGROUND_COMPLETION_ROUND.get());
    }

    public static void bindRemoteDelegationProgressStage(String stage) {
        if (stage != null && !stage.isBlank()) {
            CURRENT_REMOTE_DELEGATION_PROGRESS_STAGE.set(stage);
        } else {
            CURRENT_REMOTE_DELEGATION_PROGRESS_STAGE.remove();
        }
    }

    public static String getRemoteDelegationProgressStage() {
        return CURRENT_REMOTE_DELEGATION_PROGRESS_STAGE.get();
    }

    public static void bindRemoteDelegationProgressPayload(RemoteDelegationProgressPayload payload) {
        if (payload != null) {
            CURRENT_REMOTE_DELEGATION_PROGRESS_PAYLOAD.set(payload);
        } else {
            CURRENT_REMOTE_DELEGATION_PROGRESS_PAYLOAD.remove();
        }
    }

    public static RemoteDelegationProgressPayload getRemoteDelegationProgressPayload() {
        return CURRENT_REMOTE_DELEGATION_PROGRESS_PAYLOAD.get();
    }

    /** Stage from bound payload, else thread-local stage string. */
    public static String remoteProgressStage() {
        RemoteDelegationProgressPayload payload = getRemoteDelegationProgressPayload();
        if (payload != null && payload.getStage() != null && !payload.getStage().isBlank()) {
            return payload.getStage();
        }
        return getRemoteDelegationProgressStage();
    }

    public static String remoteProgressMessage() {
        RemoteDelegationProgressPayload payload = getRemoteDelegationProgressPayload();
        if (!(payload != null)) {
            throw new IllegalStateException("remoteProgressMessage() returned no value");
        }
        return payload.getMessage();
    }

    public static String remoteProgressMcpTaskId() {
        RemoteDelegationProgressPayload payload = getRemoteDelegationProgressPayload();
        if (!(payload != null)) {
            throw new IllegalStateException("remoteProgressMcpTaskId() returned no value");
        }
        return payload.getMcpTaskId();
    }

    public static String remoteProgressA2aTaskId() {
        RemoteDelegationProgressPayload payload = getRemoteDelegationProgressPayload();
        if (!(payload != null)) {
            throw new IllegalStateException("remoteProgressA2aTaskId() returned no value");
        }
        return payload.getA2aTaskId();
    }

    public static String remoteProgressToolName() {
        RemoteDelegationProgressPayload payload = getRemoteDelegationProgressPayload();
        if (!(payload != null)) {
            throw new IllegalStateException("remoteProgressToolName() returned no value");
        }
        return payload.getToolName();
    }

    public static void bindMcpAsyncTaskProgressPayload(McpAsyncTaskProgressPayload payload) {
        if (payload != null) {
            CURRENT_MCP_ASYNC_TASK_PROGRESS_PAYLOAD.set(payload);
        } else {
            CURRENT_MCP_ASYNC_TASK_PROGRESS_PAYLOAD.remove();
        }
    }

    public static McpAsyncTaskProgressPayload getMcpAsyncTaskProgressPayload() {
        return CURRENT_MCP_ASYNC_TASK_PROGRESS_PAYLOAD.get();
    }

    /**
     * Extra key: rail-supplied assistant text that closes the current TA pair without a second LLM call.
     */
    public static final String FORCE_FINISH_TA_ASSISTANT = "force_finish_ta_assistant";

    public static void clearTaskScope() {
        CURRENT_TASK_ID.remove();
        CURRENT_STAMP_ROUND.remove();
        CURRENT_UA_TURN_SEQ.remove();
        CURRENT_BACKGROUND_COMPLETION_ROUND.remove();
        CURRENT_REMOTE_DELEGATION_PROGRESS_STAGE.remove();
        CURRENT_REMOTE_DELEGATION_PROGRESS_PAYLOAD.remove();
        CURRENT_MCP_ASYNC_TASK_PROGRESS_PAYLOAD.remove();
        CURRENT_MERGE_SHARED_SESSION_HISTORY.remove();
    }

    public static String currentTaskId() {
        return CURRENT_TASK_ID.get();
    }

    /** Host react task id for delegation rails. */
    public static String currentHostTaskId() {
        return currentTaskId();
    }

    public static int currentUaTurnSeq() {
        Integer seq = CURRENT_UA_TURN_SEQ.get();
        return seq != null ? seq : 0;
    }

    /** Host UA turn sequence for delegation rails. */
    public static int currentHostUaTurnSeq() {
        return currentUaTurnSeq();
    }

    public static Integer stampRoundOrNull() {
        return CURRENT_STAMP_ROUND.get();
    }

    public static void setStampRound(int iteration) {
        CURRENT_STAMP_ROUND.set(iteration);
    }

    public static void clearStampRound() {
        CURRENT_STAMP_ROUND.remove();
    }

    public static ContextEngine resolveContextEngine(AgentCallbackContext ctx) {
        if (ctx == null || ctx.getExtra() == null) {
            throw new IllegalStateException("resolveContextEngine() returned no value");
        }
        Object value = ctx.getExtra().get(CONTEXT_ENGINE_EXTRA_KEY);
        if (!(value instanceof ContextEngine contextEngine)) {
            throw new IllegalStateException("resolveContextEngine() returned no value");
        }
        return contextEngine;
    }
}
