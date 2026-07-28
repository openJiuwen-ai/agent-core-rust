/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp;

import java.io.IOException;
import java.util.Locale;

/**
 * Detects transport-layer MCP failures that warrant reconnect + one retry.
 */
public final class McpTransportFailures {

    private static final String[] TRANSPORT_MESSAGE_FRAGMENTS = {
            "not connected",
            "session with server terminated",
            "does not recognize session",
            "connection reset",
            "connection refused",
            "broken pipe",
    };

    private McpTransportFailures() {
    }

    /**
     * Returns true when the failure is likely due to a broken transport connection.
     */
    public static boolean isConnectionFailure(Throwable throwable) {
        if (throwable == null) {
            return false;
        }
        Throwable cursor = throwable;
        while (cursor != null) {
            if (cursor instanceof IOException) {
                return true;
            }
            if (hasTransportMessage(cursor)) {
                return true;
            }
            cursor = cursor.getCause();
        }
        return false;
    }

    private static boolean hasTransportMessage(Throwable throwable) {
        String message = throwable.getMessage();
        if (message == null || message.isBlank()) {
            return false;
        }
        String lower = message.toLowerCase(Locale.ROOT);
        for (String fragment : TRANSPORT_MESSAGE_FRAGMENTS) {
            if (lower.contains(fragment)) {
                return true;
            }
        }
        return false;
    }
}
