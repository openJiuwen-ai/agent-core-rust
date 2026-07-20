/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

/**
 * SPI for formatting synthetic TA placeholder messages when a new user turn commits in-flight delegations.
 * <p>
 * Register on {@link com.openjiuwen.core.controller.react.ReactRuntimeConfig} so
 * {@link InFlightPlaceholderService} uses the same formatter when writing to the shared session buffer.
 */
@FunctionalInterface
public interface InFlightPlaceholderFormatter {

    InFlightPlaceholderFormatter DEFAULT = DefaultInFlightPlaceholderFormatter.INSTANCE;

    /**
     * @param delegation in-flight remote delegation metadata (call id, tool name, original user query, etc.)
     * @return synthetic tool and assistant message bodies for the placeholder TA pair
     */
    InFlightPlaceholderContent format(InFlightDelegation delegation);
}
