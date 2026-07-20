/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

/**
 * SPI for formatting background delegation completion {@code U*} synthetic user text.
 * <p>
 * Register on {@link com.openjiuwen.core.controller.react.ReactRuntimeConfig} so the same
 * formatter is used when building the {@link com.openjiuwen.core.controller.schema.InputEvent}
 * and when {@link com.openjiuwen.core.controller.react.ReactLoop} presents the user turn to the model.
 */
@FunctionalInterface
public interface BackgroundCompletionQueryFormatter {

    BackgroundCompletionQueryFormatter DEFAULT = DefaultBackgroundCompletionQueryFormatter.INSTANCE;

    /**
     * @param payload remote delegation completion details including embedded tool result
     * @return synthetic user query text for the background react round
     */
    String format(BackgroundDelegationCompletionPayload payload);
}
