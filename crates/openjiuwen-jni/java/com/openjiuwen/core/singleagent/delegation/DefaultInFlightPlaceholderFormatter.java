/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

/**
 * Default {@link InFlightPlaceholderFormatter} matching legacy hardcoded placeholder text.
 */
public final class DefaultInFlightPlaceholderFormatter implements InFlightPlaceholderFormatter {

    public static final DefaultInFlightPlaceholderFormatter INSTANCE =
            new DefaultInFlightPlaceholderFormatter();

    private DefaultInFlightPlaceholderFormatter() {
    }

    @Override
    public InFlightPlaceholderContent format(InFlightDelegation delegation) {
        if (delegation == null) {
            return new InFlightPlaceholderContent("", "");
        }
        String toolName = delegation.getToolName();
        return new InFlightPlaceholderContent(
                formatToolMessageContent(toolName, delegation.getUserQuery()),
                formatAssistantMessageContent(toolName));
    }

    static String formatToolMessageContent(String toolName, String userQuery) {
        String queryPart = userQuery != null && !userQuery.isBlank()
                ? "（" + userQuery.trim() + "）"
                : "";
        return "[synthetic/in_flight] " + toolName + queryPart + " 正在后台执行…";
    }

    static String formatAssistantMessageContent(String toolName) {
        return "已知 " + toolName + " 已在后台执行，我将先处理用户的新请求。";
    }
}
