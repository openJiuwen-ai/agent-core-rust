/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.session.AgentSessionApi;

/**
 * Narrow duplex controller surface for capability packages (delegation/mcp) without depending on
 * root assembly types.
 */
public interface DuplexControllerApi {

    void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload);

    void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload,
            BackgroundCompletionQueryFormatter queryFormatter);

    void publishRemoteDelegationProgress(
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload);

    void publishMcpAsyncTaskProgress(
            AgentSessionApi session,
            McpAsyncTaskProgressPayload payload);

    ControllerConfig getConfig();
}
