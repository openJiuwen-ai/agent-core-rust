/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

/**
 * Shared URL helpers for JSON-RPC A2A endpoints.
 */
public final class A2aUrlUtils {

    private A2aUrlUtils() {
    }

    public static String normalizeJsonRpcUrl(String url) {
        String normalized = url.endsWith("/") ? url.substring(0, url.length() - 1) : url;
        if (normalized.endsWith(A2aConstants.JSON_RPC_PATH)) {
            return normalized;
        }
        if (normalized.endsWith(A2aConstants.WELL_KNOWN_AGENT_CARD_PATH)) {
            normalized = normalized.substring(
                    0, normalized.length() - A2aConstants.WELL_KNOWN_AGENT_CARD_PATH.length());
        }
        return normalized.endsWith(A2aConstants.JSON_RPC_PATH)
                ? normalized
                : normalized + A2aConstants.JSON_RPC_PATH;
    }

    public static String appendJsonRpcPath(String baseUrl) {
        if (baseUrl.endsWith(A2aConstants.JSON_RPC_PATH)) {
            return baseUrl;
        }
        return baseUrl + A2aConstants.JSON_RPC_PATH;
    }
}
