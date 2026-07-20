/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Process-wide registry linking MCP async task ids to SA delegation context.
 */
public final class AsyncDelegationBridgeRegistry {

    private static final Map<String, AsyncDelegationBridge> BY_MCP_TASK_ID = new ConcurrentHashMap<>();
    private static final Map<String, AsyncDelegationBridge> BY_DELEGATE_SESSION = new ConcurrentHashMap<>();

    private AsyncDelegationBridgeRegistry() {
    }

    public static void register(AsyncDelegationBridge bridge) {
        if (bridge == null || bridge.getMcpTaskId() == null || bridge.getMcpTaskId().isBlank()) {
            return;
        }
        BY_MCP_TASK_ID.put(bridge.getMcpTaskId(), bridge);
        if (bridge.getDelegateSessionId() != null && !bridge.getDelegateSessionId().isBlank()) {
            BY_DELEGATE_SESSION.put(bridge.getDelegateSessionId(), bridge);
        }
    }

    public static AsyncDelegationBridge getByMcpTaskId(String mcpTaskId) {
        return mcpTaskId == null ? null : BY_MCP_TASK_ID.get(mcpTaskId);
    }

    public static AsyncDelegationBridge getByDelegateSessionId(String delegateSessionId) {
        return delegateSessionId == null ? null : BY_DELEGATE_SESSION.get(delegateSessionId);
    }

    /**
     * Scheme 2 supersede: resolve the live A2A host on {@code delegateSessionId} when an older
     * {@code supersededMcpTaskId} was cancelled — returns T2's task id when a newer bridge exists.
     */
    public static String resolveLiveA2aTaskId(String delegateSessionId, String supersededMcpTaskId) {
        AsyncDelegationBridge live = getByDelegateSessionId(delegateSessionId);
        if (live == null || live.getA2aTaskId() == null || live.getA2aTaskId().isBlank()) {
            return null;
        }
        if (supersededMcpTaskId != null
                && supersededMcpTaskId.equals(live.getMcpTaskId())) {
            return null;
        }
        return live.getA2aTaskId();
    }

    public static void remove(String mcpTaskId) {
        if (mcpTaskId == null) {
            return;
        }
        AsyncDelegationBridge removed = BY_MCP_TASK_ID.remove(mcpTaskId);
        if (removed != null && removed.getDelegateSessionId() != null) {
            BY_DELEGATE_SESSION.remove(removed.getDelegateSessionId(), removed);
        }
    }

    /** Clears all entries — test only. */
    static void clearForTests() {
        BY_MCP_TASK_ID.clear();
        BY_DELEGATE_SESSION.clear();
    }
}
