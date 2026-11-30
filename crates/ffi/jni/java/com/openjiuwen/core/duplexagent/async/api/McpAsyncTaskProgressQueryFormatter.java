/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

import com.openjiuwen.jni.JniGatedBargeCancel;

/**
 * SPI for formatting MCP async task progress {@code U*} synthetic user text (4a).
 * <p>
 * Register on {@link com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig} so the same
 * formatter is used when building the {@link com.openjiuwen.core.controller.schema.InputEvent}.
 */
@FunctionalInterface
public interface McpAsyncTaskProgressQueryFormatter {

    /**
     * Default text matching legacy {@code buildSyntheticUserQuery} (behaviour in the Rust core).
     * Keeps {@link McpAsyncTaskProgressPayload#SYNTHETIC_USER_QUERY_PREFIX}.
     */
    McpAsyncTaskProgressQueryFormatter DEFAULT = payload -> {
        if (payload == null) {
            return "";
        }
        return JniGatedBargeCancel.nativeMcpAsyncTaskProgressQuery(
                payload.getMessage(),
                payload.getStage(),
                payload.getMcpTaskId());
    };

    /**
     * @param payload MCP async task progress details
     * @return synthetic user query text for the progress react round
     */
    String format(McpAsyncTaskProgressPayload payload);
}
