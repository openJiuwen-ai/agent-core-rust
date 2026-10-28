/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * Synthetic T*A* pair text committed when a new user turn arrives while a remote
 * delegation is still in-flight.
 */
public record SyntheticTaContent(String toolMessageContent, String assistantMessageContent) {

    public SyntheticTaContent {
        toolMessageContent = toolMessageContent != null ? toolMessageContent : "";
        assistantMessageContent = assistantMessageContent != null ? assistantMessageContent : "";
    }
}
