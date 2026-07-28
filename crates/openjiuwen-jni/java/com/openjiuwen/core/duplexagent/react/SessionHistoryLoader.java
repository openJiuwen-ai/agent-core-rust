/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.foundation.llm.schema.BaseMessage;

import java.util.List;

/**
 * Loads conversation history to seed a new session before the first user message.
 * <p>
 * Invoked only when the session has no persisted {@code context} state yet.
 */
@FunctionalInterface
public interface SessionHistoryLoader {

    /**
     * @param agentId   agent identifier from {@link ReactRuntimeConfig}
     * @param sessionId current session id
     * @return seed messages (user/assistant/tool only; no system), or empty/null if none
     */
    List<BaseMessage> load(String agentId, String sessionId);
}
