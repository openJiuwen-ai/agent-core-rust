/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import com.openjiuwen.core.duplexagent.schema.MessageStamper;

/**
 * Parallel react isolation for model calls.
 * <p>
 * Committed session-buffer pairs (UA/TA) remain visible across tasks so a later query can see
 * earlier committed {@code U1 A1} while another task's react loop is still running. Only
 * {@link MessageStamper#MODEL_CALL_EPHEMERAL_KEY} scratch (deferred user text, staging tool rows)
 * from other tasks is removed.
 * <p>
 * Background completion rounds use a separate {@code background-{taskId}} buffer; visibility
 * into the shared buffer is opt-in via {@link BackgroundHistoryRail}.
 */
public final class TaskScopedModelFilterRail extends AgentRail {

    @Override
    public void beforeModelCall(AgentCallbackContext ctx) {
        String taskId = resolveTaskRef(ctx);
        if (taskId == null || !(ctx.getInputs() instanceof ModelCallInputs inputs)) {
            return;
        }
        List<Object> messages = inputs.getMessages();
        if (messages == null || messages.isEmpty()) {
            return;
        }
        List<Object> filtered = new ArrayList<>(messages.size());
        for (Object message : messages) {
            if (isVisibleToTask(message, taskId)) {
                filtered.add(message);
            }
        }
        inputs.setMessages(filtered);
    }

    private static String resolveTaskRef(AgentCallbackContext ctx) {
        if (ctx == null || ctx.getExtra() == null) {
            return null;
        }
        Object value = ctx.getExtra().get(MessageStamper.TASK_REF_KEY);
        if (value == null) {
            return null;
        }
        String taskId = String.valueOf(value);
        return taskId.isBlank() ? null : taskId;
    }

    private static boolean isVisibleToTask(Object message, String taskId) {
        if (!(message instanceof BaseMessage baseMessage)) {
            return true;
        }
        if (message instanceof SystemMessage || "system".equals(baseMessage.getRole())) {
            return true;
        }
        Map<String, Object> metadata = baseMessage.getMetadata();
        if (metadata == null || !Boolean.TRUE.equals(metadata.get(MessageStamper.MODEL_CALL_EPHEMERAL_KEY))) {
            return true;
        }
        return taskId.equals(metadata.get(MessageStamper.TASK_REF_KEY));
    }
}
