/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.rails;

import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;

/**
 * Thin-shell placeholder for the MCP input_resp (Path C) rail.
 * <p>
 * The behaviour lives in the rust core:
 * {@code crates/openjiuwen-core/src/duplexagent/async_tasks/rails/mcp_input_resp_rail.rs},
 * installed by {@code DuplexReActAgent.configure} when
 * {@code enableMcpInputResp} is true. This Java class exists only so
 * {@link DuplexDelegationRails#forMcpInputResp()} keeps the public API shape
 * of the gold kernel; it carries no logic here.
 */
public final class McpInputRespRail extends AgentRail {

    public McpInputRespRail() {
        setPriority(12);
    }

    @Override
    public void beforeModelCall(AgentCallbackContext ctx) {
        // no-op: rust core installs the Path C rail
    }

    @Override
    public void beforeToolCall(AgentCallbackContext ctx) {
        // no-op: rust core installs the Path C rail
    }

    @Override
    public void afterToolCall(AgentCallbackContext ctx) {
        // no-op: rust core installs the Path C rail
    }
}
