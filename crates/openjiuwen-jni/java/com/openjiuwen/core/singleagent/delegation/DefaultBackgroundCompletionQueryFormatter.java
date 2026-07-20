/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

/**
 * Default {@link BackgroundCompletionQueryFormatter} matching legacy {@code buildSyntheticUserQuery} text.
 */
public final class DefaultBackgroundCompletionQueryFormatter implements BackgroundCompletionQueryFormatter {

    public static final DefaultBackgroundCompletionQueryFormatter INSTANCE =
            new DefaultBackgroundCompletionQueryFormatter();

    private DefaultBackgroundCompletionQueryFormatter() {
    }

    @Override
    public String format(BackgroundDelegationCompletionPayload payload) {
        if (payload == null) {
            return "";
        }
        String queryPart = payload.getUserQuery() != null && !payload.getUserQuery().isBlank()
                ? "（原请求：" + payload.getUserQuery().trim() + "）"
                : "";
        String toolContent = BackgroundDelegationCompletionPayload.formatToolContent(payload);
        return "后台委派已完成：" + payload.getToolName() + queryPart
                + "。工具结果：\n" + toolContent;
    }
}
