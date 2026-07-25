/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

/**
 * Synthetic TA pair text committed when a new user turn arrives while a remote delegation is in-flight.
 */
public record InFlightPlaceholderContent(String toolMessageContent, String assistantMessageContent) {

    public InFlightPlaceholderContent {
        toolMessageContent = toolMessageContent != null ? toolMessageContent : "";
        assistantMessageContent = assistantMessageContent != null ? assistantMessageContent : "";
    }
}
