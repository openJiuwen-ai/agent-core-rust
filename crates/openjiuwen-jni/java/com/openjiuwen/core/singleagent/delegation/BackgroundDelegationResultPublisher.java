/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.CockpitAbilityManager;
import com.openjiuwen.core.foundation.tool.mcp.tasks.McpAsyncTaskResultSink;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Pushes background-delegation completion summaries to the demo async SSE channel
 * ({@link McpAsyncTaskResultSink}), since the originating user SSE may already be closed.
 */
public final class BackgroundDelegationResultPublisher {

    public static final String STAGE_BACKGROUND_DELEGATION_COMPLETE = "background_delegation_complete";

    private BackgroundDelegationResultPublisher() {
    }

    public static void publishCompletion(
            AbilityManager abilityManager,
            AgentSessionApi session,
            Task task,
            Map<String, Object> result) {
        McpAsyncTaskResultSink sink = resolveSink(abilityManager);
        if (sink == null || session == null) {
            return;
        }
        String message = extractLlmMessage(result);
        if (message.isBlank()) {
            Loggers.AGENT.warning(
                    "Background delegation completion produced empty client message, sessionId={}",
                    session.getSessionId());
            return;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("stage", STAGE_BACKGROUND_DELEGATION_COMPLETE);
        payload.put("message", message);
        copyCallId(task, payload);
        copyToolName(task, payload);
        sink.publish(session.getSessionId(), payload);
        Loggers.AGENT.info(
                "Published background delegation completion to client sessionId={}, messageLen={}",
                session.getSessionId(),
                message.length());
    }

    public static void publishFailure(
            AbilityManager abilityManager,
            AgentSessionApi session,
            Task task,
            String errorMessage) {
        McpAsyncTaskResultSink sink = resolveSink(abilityManager);
        if (sink == null || session == null) {
            return;
        }
        String message = errorMessage != null && !errorMessage.isBlank()
                ? errorMessage
                : "后台委派完成轮次执行失败";
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("stage", STAGE_BACKGROUND_DELEGATION_COMPLETE);
        payload.put("message", message);
        payload.put("error", true);
        copyCallId(task, payload);
        copyToolName(task, payload);
        sink.publish(session.getSessionId(), payload);
        Loggers.AGENT.warning(
                "Published background delegation completion failure to client sessionId={}, message={}",
                session.getSessionId(),
                message);
    }

    private static McpAsyncTaskResultSink resolveSink(AbilityManager abilityManager) {
        return abilityManager instanceof CockpitAbilityManager cockpit
                ? cockpit.getMcpAsyncTaskResultSink()
                : null;
    }

    static String extractLlmMessage(Map<String, Object> result) {
        if (result == null) {
            return "";
        }
        Object output = result.get("output");
        if (output != null && !String.valueOf(output).isBlank()) {
            return String.valueOf(output).trim();
        }
        Object content = result.get("content");
        if (content != null && !String.valueOf(content).isBlank()) {
            return String.valueOf(content).trim();
        }
        return "";
    }

    private static String readTaskMetadata(Task task, String key) {
        if (task == null || task.getMetadata() == null) {
            return "";
        }
        Object value = task.getMetadata().get(key);
        return value != null ? String.valueOf(value).trim() : "";
    }

    private static void copyCallId(Task task, Map<String, Object> payload) {
        if (task == null || task.getMetadata() == null) {
            return;
        }
        Object callId = task.getMetadata().get(InFlightDelegationKeys.METADATA_EVENT_CALL_ID);
        if (callId != null) {
            payload.put("call_id", callId.toString());
        }
    }

    private static void copyToolName(Task task, Map<String, Object> payload) {
        String toolName = readTaskMetadata(task, InFlightDelegationKeys.METADATA_EVENT_TOOL_NAME);
        if (!toolName.isBlank()) {
            payload.put("tool_name", toolName);
        }
    }
}
