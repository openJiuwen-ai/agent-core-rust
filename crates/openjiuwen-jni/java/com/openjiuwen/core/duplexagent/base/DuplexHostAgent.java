/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.duplexagent.schema.InFlightPlaceholderFormatter;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.schema.AgentCard;

/**
 * Host agent surface used by orchestration/capability packages without importing root
 * {@code ReActControllerAgent}.
 */
public interface DuplexHostAgent {

    DuplexControllerApi getDuplexController();

    AbilityManager getAbilityManager();

    AgentCard getCard();

    /**
     * Formatter for in-flight placeholder T/A; never null (falls back to DEFAULT).
     */
    InFlightPlaceholderFormatter getInFlightPlaceholderFormatter();

    /**
     * When true, background-completion rounds publish via
     * {@code BackgroundDelegationResultPublisher} (ASYNC_SUMMARY).
     */
    boolean publishBackgroundCompletionAsAsyncSummary();
}
