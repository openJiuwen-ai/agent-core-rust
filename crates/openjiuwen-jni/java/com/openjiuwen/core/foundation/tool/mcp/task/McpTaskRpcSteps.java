/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

import io.modelcontextprotocol.client.McpSyncClient;
import io.modelcontextprotocol.spec.McpSchema;

import java.util.Map;

/**
 * Step-wise MCP task RPC primitives for asynchronous task runners.
 * <p>
 * Each method is one JSON-RPC round-trip (create / get / update / result),
 * letting a caller drive the task lifecycle incrementally instead of blocking
 * on the whole loop. All methods live in the {@code tasks} package so they can
 * reach {@link McpTaskJsonRpc}'s package-private builders/parsers.
 */
public final class McpTaskRpcSteps {

    /** Default TTL (ms) applied when creating a task. */
    public static final long DEFAULT_TASK_TTL_MS = 600_000L;

    private McpTaskRpcSteps() {
    }

    /**
     * Send the task-augmented {@code tools/call} and return the initial task
     * state. When the server short-circuits to a direct CallToolResult (no
     * task created), the returned state is terminal {@code completed} with the
     * direct result inlined as {@code finalResult}.
     */
    public static McpTaskState createTask(
            McpSyncClient syncClient,
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta) {
        Map<String, Object> response = McpSdkRpcSupport.sendRequest(
                syncClient,
                "tools/call",
                McpTaskJsonRpc.buildTaskToolCallParams(toolName, arguments, DEFAULT_TASK_TTL_MS, meta));
        if (McpTaskJsonRpc.isDirectToolResult(response)) {
            return directAsCompletedState(response);
        }
        return McpTaskJsonRpc.parseTaskState(response);
    }

    /**
     * Fetch the current task state via {@code tasks/get}.
     */
    public static McpTaskState getTask(McpSyncClient syncClient, String taskId) {
        Map<String, Object> response = McpSdkRpcSupport.sendRequest(
                syncClient,
                "tasks/get",
                McpTaskJsonRpc.buildGetTaskParams(taskId));
        return McpTaskJsonRpc.parseTaskState(response);
    }

    /**
     * Submit client responses to outstanding {@code inputRequests} via
     * {@code tasks/update}. {@code inputResponses} is keyed by the same keys
     * the server used in {@code inputRequests}.
     */
    public static void submitTaskUpdate(
            McpSyncClient syncClient,
            String taskId,
            Map<String, Object> inputResponses) {
        // tasks/update returns an empty acknowledgement (a plain result).
        McpSdkRpcSupport.sendRequest(
                syncClient,
                "tasks/update",
                McpTaskJsonRpc.buildTaskUpdateParams(taskId, inputResponses));
    }

    /**
     * Read the terminal CallToolResult. Spec-compliant servers inline the
     * result in the last {@code tasks/get} response, so this prefers the
     * inlined {@code finalResult} and only falls back to {@code tasks/result}
     * when the server provided none (older protocol).
     */
    public static McpSchema.CallToolResult fetchFinalResult(McpSyncClient syncClient, McpTaskState task) {
        if (task.status() == McpTaskStatus.FAILED || task.status() == McpTaskStatus.CANCELLED) {
            String message = task.statusMessage() != null && !task.statusMessage().isBlank()
                    ? task.statusMessage()
                    : "MCP task " + task.status().value();
            return McpSchema.CallToolResult.builder()
                    .isError(true)
                    .addTextContent(message)
                    .build();
        }
        Object finalResult = task.finalResult();
        if (finalResult instanceof Map<?, ?> resultMap && !resultMap.isEmpty()) {
            return McpTaskJsonRpc.toCallToolResult(McpSdkRpcSupport.toPlainMap(resultMap));
        }
        if (finalResult != null) {
            return McpSchema.CallToolResult.builder()
                    .isError(false)
                    .addTextContent(String.valueOf(finalResult))
                    .build();
        }
        return McpSdkRpcSupport.sendToolResultRequest(
                syncClient,
                "tasks/result",
                McpTaskJsonRpc.buildTaskResultParams(task.taskId()));
    }

    /**
     * Build an {@link McpSchema.ElicitRequest} from the first outstanding
     * elicitation in a task's {@code inputRequests}.
     */
    public static McpSchema.ElicitRequest buildElicitRequest(McpTaskState task) {
        McpTaskJsonRpc.InputRequestEntry elicitation =
                McpTaskJsonRpc.firstElicitationRequest(task.inputRequests());
        if (elicitation == null) {
            return McpElicitSupport.formRequest(
                    "MCP task " + task.taskId() + " requires input",
                    Map.of());
        }
        Map<String, Object> params = elicitation.params();
        String message = params.get("message") instanceof String msg && !msg.isBlank()
                ? msg
                : "MCP task " + task.taskId() + " requires input";
        Object schemaRaw = params.get("requestedSchema");
        Map<String, Object> requestedSchema = schemaRaw instanceof Map<?, ?> schemaMap
                ? McpSdkRpcSupport.toPlainMap(schemaMap)
                : Map.of();
        return McpElicitSupport.formRequest(message, requestedSchema);
    }

    /**
     * @return the first outstanding elicitation entry (key + params), or
     *         {@code null} when none is present.
     */
    public static McpTaskJsonRpc.InputRequestEntry firstElicitation(McpTaskState task) {
        return McpTaskJsonRpc.firstElicitationRequest(task.inputRequests());
    }

    public static boolean hasOutstandingElicitation(McpTaskState task) {
        return firstElicitation(task) != null;
    }

    public static String firstElicitationKey(McpTaskState task) {
        McpTaskJsonRpc.InputRequestEntry elicitation = firstElicitation(task);
        return elicitation != null ? elicitation.key() : null;
    }

    public static Map<String, Object> inputResponsesForElicitResult(
            McpTaskState task,
            McpSchema.ElicitResult result) {
        McpTaskJsonRpc.InputRequestEntry elicitation = firstElicitation(task);
        if (elicitation == null) {
            return Map.of();
        }
        return elicitResponseForKey(elicitation, result);
    }

    /**
     * Wrap an {@link McpSchema.ElicitResult} into an {@code inputResponses}
     * map keyed by the elicitation's key, ready for {@link #submitTaskUpdate}.
     */
    public static Map<String, Object> elicitResponseForKey(
            McpTaskJsonRpc.InputRequestEntry elicitation,
            McpSchema.ElicitResult result) {
        return Map.of(elicitation.key(), McpTaskJsonRpc.elicitResultToInputResponse(result));
    }

    /** Wire helpers for non-SDK transports (e.g. {@link com.openjiuwen.core.foundation.tool.mcp.client.RustTaskMcpClient}). */
    public static Map<String, Object> taskToolCallParams(
            String toolName, Map<String, Object> arguments, Map<String, Object> meta) {
        return McpTaskJsonRpc.buildTaskToolCallParams(toolName, arguments, DEFAULT_TASK_TTL_MS, meta);
    }

    public static boolean isDirectToolResult(Map<String, Object> response) {
        return McpTaskJsonRpc.isDirectToolResult(response);
    }

    public static McpTaskState parseTaskState(Map<String, Object> response) {
        return McpTaskJsonRpc.parseTaskState(response);
    }

    public static Map<String, Object> getTaskParams(String taskId) {
        return McpTaskJsonRpc.buildGetTaskParams(taskId);
    }

    public static Map<String, Object> taskUpdateParams(String taskId, Map<String, Object> responsePayload) {
        return McpTaskJsonRpc.buildTaskUpdateParams(taskId, responsePayload);
    }

    public static Map<String, Object> taskResultParams(String taskId) {
        return McpTaskJsonRpc.buildTaskResultParams(taskId);
    }

    public static McpSchema.CallToolResult toCallToolResult(Map<String, Object> response) {
        return McpTaskJsonRpc.toCallToolResult(response);
    }

    public static Map<String, Object> toPlainMap(Object value) {
        return McpSdkRpcSupport.toPlainMap(value);
    }

    public static McpTaskState directToolResultAsCompletedState(Map<String, Object> response) {
        return directAsCompletedState(response);
    }

    private static McpTaskState directAsCompletedState(Map<String, Object> directResponse) {
        // Represent a direct CallToolResult as a terminal completed task so the
        // async runner can treat it uniformly.
        return new McpTaskState(
                "direct-" + Integer.toHexString(directResponse.hashCode()),
                McpTaskStatus.COMPLETED,
                null,
                0L,
                null,
                Map.of(),
                directResponse);
    }
}
