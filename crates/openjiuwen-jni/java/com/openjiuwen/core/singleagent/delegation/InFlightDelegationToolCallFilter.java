/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.session.Session;

import java.util.List;
import java.util.Map;

/**
 * Helper for remote-agent tool-call argument parsing.
 * <p>
 * Formerly dropped duplicate same-tool+query calls while one was in-flight. That starved
 * barge handoff (planned {@code *-agent} toolCalls must still execute / queue). Filtering
 * is intentionally a no-op; callers should always run the planned toolCalls.
 */
public final class InFlightDelegationToolCallFilter {

    private InFlightDelegationToolCallFilter() {
    }

    /**
     * Identity transform — planned toolCalls are never dropped for in-flight duplicates.
     */
    public static List<ToolCall> filterDuplicates(Session session, List<ToolCall> toolCalls) {
        return toolCalls;
    }

    static String extractQueryFromToolArgs(Object toolArgs) {
        Map<String, Object> args = DelegationToolArgsUtil.parseArgs(toolArgs);
        Object query = args.get("query");
        if (query == null) {
            return null;
        }
        String text = String.valueOf(query);
        return text.isBlank() ? null : text.trim();
    }
}
