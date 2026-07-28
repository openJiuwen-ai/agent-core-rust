/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * SPI for formatting background delegation completion {@code U*} synthetic user text.
 * <p>
 * Register on {@link com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig} so the same
 * formatter is used when building the {@link com.openjiuwen.core.controller.schema.InputEvent}
 * and when {@link com.openjiuwen.core.duplexagent.react.ReactLoop} presents the user turn to the model.
 */
@FunctionalInterface
public interface BackgroundCompletionQueryFormatter {

    /**
     * Default text matching legacy {@code buildSyntheticUserQuery} (no dependency on
     * {@code delegation} default impl classes).
     */
    BackgroundCompletionQueryFormatter DEFAULT = payload -> {
        if (payload == null) {
            return "";
        }
        String queryPart = payload.getUserQuery() != null && !payload.getUserQuery().isBlank()
                ? "（原请求：" + payload.getUserQuery().trim() + "）"
                : "";
        String toolContent = BackgroundDelegationCompletionPayload.formatToolContent(payload);
        return "后台委派已完成：" + payload.getToolName() + queryPart
                + "。工具结果：\n" + toolContent;
    };

    /**
     * @param payload remote delegation completion details including embedded tool result
     * @return synthetic user query text for the background react round
     */
    String format(BackgroundDelegationCompletionPayload payload);
}
