/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * SPI for formatting synthetic T*A* messages when a new user turn commits in-flight
 * delegations (close the interrupted round before handling the barge).
 * <p>
 * Register on {@link com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig}. Takes tool name /
 * user query rather than {@code InFlightDelegation} so this contract stays free of the
 * {@code delegation} implementation package.
 */
@FunctionalInterface
public interface InFlightSyntheticTaFormatter {

    InFlightSyntheticTaFormatter DEFAULT = (toolName, userQuery) -> {
        if (toolName == null && (userQuery == null || userQuery.isBlank())) {
            return new SyntheticTaContent("", "");
        }
        String name = toolName != null ? toolName : "";
        String queryPart = userQuery != null && !userQuery.isBlank()
                ? "（" + userQuery.trim() + "）"
                : "";
        return new SyntheticTaContent(
                "[synthetic/in_flight] " + name + queryPart + " 正在后台执行…",
                "已知 " + name + " 已在后台执行，我将先处理用户的新请求。");
    };

    /**
     * @param toolName  remote tool name (may be null)
     * @param userQuery original user query at dispatch time (may be null)
     * @return synthetic tool and assistant message bodies for the T*A* pair
     */
    SyntheticTaContent format(String toolName, String userQuery);
}
