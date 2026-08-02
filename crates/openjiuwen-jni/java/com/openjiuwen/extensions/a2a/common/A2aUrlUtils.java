/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import com.openjiuwen.jni.JniA2aClient;

/**
 * Shared URL helpers for JSON-RPC A2A endpoints.
 *
 * <p><b>Sink status (Chunk H-2, 2026-08-02):</b> thin shell — both methods
 * delegate to Rust {@code transformer::normalize_json_rpc_url} /
 * {@code append_json_rpc_path} via {@link JniA2aClient}.
 */
public final class A2aUrlUtils {

    private A2aUrlUtils() {
    }

    public static String normalizeJsonRpcUrl(String url) {
        return JniA2aClient.normalizeJsonRpcUrl(url);
    }

    public static String appendJsonRpcPath(String baseUrl) {
        return JniA2aClient.appendJsonRpcPath(baseUrl);
    }
}
