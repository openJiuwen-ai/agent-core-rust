/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskOperations;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressSupport;
import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridge;
import com.openjiuwen.core.duplexagent.schema.AsyncDelegationBridgeRegistry;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;

import java.util.Map;

/**
 * Public API for deferred A2A handoff settle, MCP↔A2A bridge correlation, and
 * remote/MCP progress stage constants.
 * <p>
 * Prefer this over {@link DeferredA2aHandoffSettle} / {@link AsyncDelegationBridgeRegistry} /
 * {@link RemoteDelegationProgressPayload} stage constants / {@link McpAsyncTaskProgressSupport}.
 */
public final class DuplexAsyncDelegationHandoff {

    public static final String RESULT_TYPE_DELEGATION_PROGRESS =
            DeferredA2aHandoffSettle.RESULT_TYPE_DELEGATION_PROGRESS;

    public static final String ASYNC_TASK_ID_KEY = McpAsyncTaskContracts.ASYNC_TASK_ID_KEY;
    public static final String TASK_LOST_MESSAGE = McpAsyncTaskContracts.TASK_LOST_MESSAGE;

    public static final String STAGE_WORKING = RemoteDelegationProgressPayload.STAGE_WORKING;
    public static final String STAGE_INPUT_REQUIRED = RemoteDelegationProgressPayload.STAGE_INPUT_REQUIRED;
    public static final String STAGE_COMPLETED = RemoteDelegationProgressPayload.STAGE_COMPLETED;
    public static final String STAGE_CANCELLED = RemoteDelegationProgressPayload.STAGE_CANCELLED;
    public static final String STAGE_FAILED = RemoteDelegationProgressPayload.STAGE_FAILED;

    private DuplexAsyncDelegationHandoff() {
    }

    // --- deferred settle ---

    public static String currentA2aTaskId() {
        return DeferredA2aHandoffSettle.currentA2aTaskId();
    }

    public static void registerDeferredSettle(String a2aTaskId) {
        DeferredA2aHandoffSettle.register(a2aTaskId);
    }

    public static boolean hasPendingSettle(String a2aTaskId) {
        return DeferredA2aHandoffSettle.hasPending(a2aTaskId);
    }

    public static boolean completeSettle(String a2aTaskId, Map<String, Object> result) {
        return DeferredA2aHandoffSettle.complete(a2aTaskId, result);
    }

    public static boolean isDelegationProgressType(Object resultType) {
        return DeferredA2aHandoffSettle.isDelegationProgressType(resultType);
    }

    // --- MCP ↔ A2A bridge ---

    /**
     * Refresh the bridge row's {@code a2aTaskId} after a deferred settle slot is registered
     * for an existing MCP task (or its delegate session).
     */
    public static void refreshBridgeA2aTaskId(
            String mcpTaskId,
            String delegateSessionId,
            String a2aTaskId) {
        AsyncDelegationBridge existing = AsyncDelegationBridgeRegistry.getByMcpTaskId(mcpTaskId);
        if (existing == null) {
            existing = AsyncDelegationBridgeRegistry.getByDelegateSessionId(delegateSessionId);
        }
        if (existing == null) {
            return;
        }
        AsyncDelegationBridgeRegistry.register(AsyncDelegationBridge.builder()
                .saSessionId(existing.getSaSessionId())
                .delegateSessionId(existing.getDelegateSessionId())
                .remoteAgentId(existing.getRemoteAgentId())
                .a2aTaskId(a2aTaskId)
                .mcpTaskId(mcpTaskId)
                .delegateCallId(existing.getDelegateCallId())
                .build());
    }

    public static String a2aTaskIdForMcp(String mcpTaskId) {
        AsyncDelegationBridge bridge = AsyncDelegationBridgeRegistry.getByMcpTaskId(mcpTaskId);
        if (bridge == null || bridge.getA2aTaskId() == null || bridge.getA2aTaskId().isBlank()) {
            return null;
        }
        return bridge.getA2aTaskId();
    }

    public static String liveA2aTaskId(String delegateSessionId, String supersededMcpTaskId) {
        return AsyncDelegationBridgeRegistry.resolveLiveA2aTaskId(delegateSessionId, supersededMcpTaskId);
    }

    public static void removeBridge(String mcpTaskId) {
        AsyncDelegationBridgeRegistry.remove(mcpTaskId);
    }

    /**
     * Resolve the DA child conversation id for bridge lookups. Prefer the bridge's own
     * {@code delegateSessionId} when the MCP row exists; otherwise synthesize from SA + agent.
     */
    public static String resolveDelegateSessionId(
            String mcpTaskId,
            String saSessionId,
            String sourceAgent) {
        if (mcpTaskId != null) {
            AsyncDelegationBridge bridge = AsyncDelegationBridgeRegistry.getByMcpTaskId(mcpTaskId);
            if (bridge != null
                    && bridge.getDelegateSessionId() != null
                    && !bridge.getDelegateSessionId().isBlank()) {
                return bridge.getDelegateSessionId();
            }
        }
        if (saSessionId != null && sourceAgent != null) {
            String delegateSessionId = saSessionId
                    + PendingRemoteDelegationKeys.DELEGATE_SESSION_INFIX
                    + sourceAgent;
            AsyncDelegationBridge live =
                    AsyncDelegationBridgeRegistry.getByDelegateSessionId(delegateSessionId);
            if (live != null
                    && live.getDelegateSessionId() != null
                    && !live.getDelegateSessionId().isBlank()) {
                return live.getDelegateSessionId();
            }
            return delegateSessionId;
        }
        return null;
    }

    // --- MCP progress resolve / settle helpers ---

    public static McpAsyncTaskProgressPayload resolveProgressPayload(String mcpTaskId) {
        return McpAsyncTaskProgressSupport.resolveProgressPayload(mcpTaskId);
    }

    public static boolean cancelTask(String mcpTaskId) {
        return McpAsyncTaskOperations.cancelTask(mcpTaskId);
    }

    public static void afterProgressSettled(String mcpTaskId, String stage) {
        McpAsyncTaskProgressSupport.afterProgressSettled(mcpTaskId, stage);
    }

    // --- test helpers ---

    public static void clearForTests() {
        AsyncDelegationBridgeRegistry.clearForTests();
        DeferredA2aHandoffSettle.clearAll();
    }

    public static void registerBridgeForTests(
            String saSessionId,
            String delegateSessionId,
            String remoteAgentId,
            String a2aTaskId,
            String mcpTaskId) {
        AsyncDelegationBridgeRegistry.register(AsyncDelegationBridge.builder()
                .saSessionId(saSessionId)
                .delegateSessionId(delegateSessionId)
                .remoteAgentId(remoteAgentId)
                .a2aTaskId(a2aTaskId)
                .mcpTaskId(mcpTaskId)
                .build());
    }
}
