/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.List;

/**
 * Loads conversation history to seed a new session {@link ModelContext} before the first user
 * message.
 * <p>
 * Invoked only when the session has no persisted {@code context} state yet.
 */
@FunctionalInterface
public interface SessionHistoryLoader {

    /**
     * @param agentId   agent identifier from runtime config
     * @param sessionId current session id
     * @return seed messages (user/assistant/tool only; no system), or empty/null if none
     */
    List<BaseMessage> load(String agentId, String sessionId);

    /**
     * Session-aware load (deviceId / env available). Default delegates to {@link #load(String, String)}.
     */
    default List<BaseMessage> load(String agentId, String sessionId, AgentSessionApi session) {
        return load(agentId, sessionId);
    }
}
