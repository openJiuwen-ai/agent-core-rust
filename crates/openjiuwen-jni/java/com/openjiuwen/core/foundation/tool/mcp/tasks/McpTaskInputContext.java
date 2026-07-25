/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import java.util.concurrent.ConcurrentHashMap;

/**
 * Thread-local and session-scoped holder for the active MCP task input handler.
 * <p>
 * Controller/task worker threads do not inherit SSE thread locals, so chat flows
 * should also {@link #registerSession(String, McpTaskInputHandler)} while streaming.
 */
public final class McpTaskInputContext {

    private static final ThreadLocal<McpTaskInputHandler> HANDLER = new ThreadLocal<>();
    private static final ConcurrentHashMap<String, McpTaskInputHandler> SESSION_HANDLERS =
            new ConcurrentHashMap<>();

    private McpTaskInputContext() {
    }

    public static void bind(McpTaskInputHandler handler) {
        HANDLER.set(handler);
    }

    public static McpTaskInputHandler handler() {
        return HANDLER.get();
    }

    public static void registerSession(String sessionId, McpTaskInputHandler handler) {
        if (sessionId == null || sessionId.isBlank() || handler == null) {
            return;
        }
        SESSION_HANDLERS.put(sessionId, handler);
    }

    public static void unregisterSession(String sessionId) {
        if (sessionId == null || sessionId.isBlank()) {
            return;
        }
        SESSION_HANDLERS.remove(sessionId);
    }

    public static McpTaskInputHandler resolve(McpTaskInputHandler explicit, String sessionId) {
        if (explicit != null) {
            return explicit;
        }
        McpTaskInputHandler threadLocal = HANDLER.get();
        if (threadLocal != null) {
            return threadLocal;
        }
        if (sessionId == null || sessionId.isBlank()) {
            return null;
        }
        return SESSION_HANDLERS.get(sessionId);
    }

    public static void clear() {
        HANDLER.remove();
    }
}
