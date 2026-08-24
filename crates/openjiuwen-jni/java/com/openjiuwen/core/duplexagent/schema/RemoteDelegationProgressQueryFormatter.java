/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.jni.JniGatedBargeCancel;

/**
 * SPI for formatting remote-delegation progress {@code U*} synthetic user text (3a).
 * <p>
 * Register on {@link com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig} so the same
 * formatter is used when building the {@link com.openjiuwen.core.controller.schema.InputEvent}
 * and when committing progress U/A pairs to the shared buffer.
 */
@FunctionalInterface
public interface RemoteDelegationProgressQueryFormatter {

    /**
     * Default text matching legacy {@code buildSyntheticUserQuery} (behaviour in the Rust core).
     * Keeps {@link RemoteDelegationProgressPayload#SYNTHETIC_USER_QUERY_PREFIX}.
     */
    RemoteDelegationProgressQueryFormatter DEFAULT = payload -> {
        if (payload == null) {
            return "";
        }
        return JniGatedBargeCancel.nativeRemoteDelegationProgressQuery(
                payload.getToolName(),
                payload.getMessage(),
                payload.getStage(),
                payload.getMcpTaskId());
    };

    /**
     * @param payload remote delegation progress details
     * @return synthetic user query text for the progress react / commit path
     */
    String format(RemoteDelegationProgressPayload payload);
}
