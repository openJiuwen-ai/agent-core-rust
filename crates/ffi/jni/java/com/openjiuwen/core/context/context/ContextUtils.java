/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context.context;

import com.openjiuwen.core.foundation.llm.schema.BaseMessage;

import java.util.ArrayList;
import java.util.List;

/**
 * Utility helper functions for manipulating and parsing conversation contexts.
 * All methods are static and stateless.
 * <p>
 * Verbatim port of agent-core-java's {@code ContextUtils} — only the pure-list
 * helpers consumed by the cockpit/demo extension are ported here. The heavier
 * token-estimation / compression-detection helpers sink to the Rust context
 * engine in Phase 3d.
 * <p>
 * Mirrors Python's {@code ContextUtils} from {@code context_engine/context/context_utils.py}.
 */
public final class ContextUtils {

    private ContextUtils() {
    }

    /**
     * Replace a range of messages with target messages.
     *
     * @param messages       the original message list
     * @param targetMessages the messages to insert in place of the range
     * @param startIndex     inclusive start index of the range to replace
     * @param endIndex       inclusive end index of the range to replace
     * @return a new list with the range replaced
     */
    public static List<BaseMessage> replaceMessages(
            List<BaseMessage> messages,
            List<BaseMessage> targetMessages,
            int startIndex,
            int endIndex) {

        if (startIndex < 0 || endIndex >= messages.size() || startIndex > endIndex) {
            throw new IndexOutOfBoundsException("Invalid start/end index");
        }
        List<BaseMessage> result = new ArrayList<>(messages.size() - (endIndex - startIndex + 1) + targetMessages.size());
        result.addAll(messages.subList(0, startIndex));
        result.addAll(targetMessages);
        result.addAll(messages.subList(endIndex + 1, messages.size()));
        return result;
    }
}
