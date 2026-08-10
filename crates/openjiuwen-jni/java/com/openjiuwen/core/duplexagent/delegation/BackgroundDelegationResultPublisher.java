/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSinkSource;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;

import java.util.LinkedHashMap;
import java.util.Map;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;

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
            Loggers.AGENT.info(
                    "[BARGE-ATTR] async_publish miss reason=sink_null sessionId={} stage={}",
                    session != null ? session.getSessionId() : null,
                    STAGE_BACKGROUND_DELEGATION_COMPLETE);
            return;
        }
        String message = extractLlmMessage(result);
        if (message.isBlank()) {
            Loggers.AGENT.warning(
                    "[BARGE-ATTR] async_publish miss reason=empty_message sessionId={}",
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
                "[BARGE-ATTR] async_publish hit sessionId={} stage={} messageLen={} callId={} toolName={}",
                session.getSessionId(),
                STAGE_BACKGROUND_DELEGATION_COMPLETE,
                message.length(),
                payload.get("call_id"),
                payload.get("tool_name"));
    }

    /**
     * When a superseded MCP task closes its original deferred A2A with {@code result_type=answer},
     * the cancelled notice no longer flows through in-flight {@code delegation_progress}. Push it
     * to the demo async SSE channel so the UI still shows {@code MCP 任务 · 取消}.
     */
    public static void publishMcpCancelledFromToolResult(
            AbilityManager abilityManager,
            AgentSessionApi session,
            Map<String, Object> toolResult,
            String toolName,
            String callId) {
        if (!isMcpCancelledToolResult(toolResult)) {
            return;
        }
        McpAsyncTaskResultSink sink = resolveSink(abilityManager);
        if (sink == null || session == null) {
            return;
        }
        String message = extractToolResultMessage(toolResult);
        if (message.isBlank()) {
            return;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("stage", RemoteDelegationProgressPayload.STAGE_CANCELLED);
        payload.put("message", message);
        String mcpTaskId = extractMetaString(toolResult, "mcp_task_id");
        if (mcpTaskId != null) {
            payload.put("mcp_task_id", mcpTaskId);
        }
        if (toolName != null && !toolName.isBlank()) {
            payload.put("tool_name", toolName);
        }
        if (callId != null && !callId.isBlank()) {
            payload.put("call_id", callId);
        }
        sink.publish(session.getSessionId(), payload);
        Loggers.AGENT.info(
                "Published MCP cancelled async progress sessionId={}, mcpTaskId={}, messageLen={}",
                session.getSessionId(),
                mcpTaskId,
                message.length());
    }

    static boolean isMcpCancelledToolResult(Map<String, Object> toolResult) {
        if (toolResult == null) {
            return false;
        }
        return RemoteDelegationProgressPayload.STAGE_CANCELLED.equalsIgnoreCase(
                extractMetaString(toolResult, "stage"));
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
        return abilityManager instanceof McpAsyncTaskResultSinkSource source
                ? source.getMcpAsyncTaskResultSink()
                : null;
    }

    static String extractLlmMessage(Map<String, Object> result) {
        return extractToolResultMessage(result);
    }

    static String extractToolResultMessage(Map<String, Object> result) {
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
        Object response = result.get("response");
        if (response != null && !String.valueOf(response).isBlank()) {
            return String.valueOf(response).trim();
        }
        return "";
    }

    @SuppressWarnings("unchecked")
    static String readMetaString(Map<String, Object> toolResult, String key) {
        return extractMetaString(toolResult, key);
    }

    @SuppressWarnings("unchecked")
    private static String extractMetaString(Map<String, Object> toolResult, String key) {
        if (toolResult == null || key == null) {
            return null;
        }
        Object meta = toolResult.get("_meta");
        if (!(meta instanceof Map<?, ?> metaMap)) {
            return null;
        }
        Object value = ((Map<String, Object>) metaMap).get(key);
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value).trim();
        return text.isEmpty() ? null : text;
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
