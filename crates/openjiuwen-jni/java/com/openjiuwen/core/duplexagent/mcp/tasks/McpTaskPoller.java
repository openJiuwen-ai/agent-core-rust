/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.mcp.tasks;

import io.modelcontextprotocol.client.McpSyncClient;
import io.modelcontextprotocol.spec.McpSchema;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.TimeUnit;

/**
 * Synchronous MCP task poller for task-augmented {@code tools/call} requests.
 * <p>
 * NOTE: This poller talks to {@link McpSyncClient} directly. Reconnect-on-transport-failure
 * is not implemented here — sync task path is deprecated in favor of async tasks.
 * If revived, poll-loop reconnect must continue the same taskId without re-issuing tools/call.
 * <p>
 * Implements the MCP Tasks extension
 * ({@code io.modelcontextprotocol/tasks}): polls {@code tasks/get} until a
 * terminal status, fulfills {@code inputRequests} via {@code tasks/update},
 * and reads the inlined {@code result} on {@code completed}.
 */
public final class McpTaskPoller {

    private static final Logger LOG = LoggerFactory.getLogger(McpTaskPoller.class);

    private static final long DEFAULT_TASK_TTL_MS = 600_000L;

    private McpTaskPoller() {
    }

    /**
     * Calls a tool with task augmentation and polls until a terminal tool result is available.
     *
     * @param meta optional user request {@code _meta} merged with the task client-capability
     *             declaration; never overwrites the capability key unless the caller sets it
     */
    public static McpSchema.CallToolResult callToolWithTasks(
            McpSyncClient syncClient,
            String toolName,
            Map<String, Object> arguments,
            Map<String, Object> meta,
            McpTaskInputHandler inputHandler,
            float timeoutSeconds) throws Exception {
        long deadlineNanos = timeoutSeconds > 0
                ? System.nanoTime() + TimeUnit.SECONDS.toNanos((long) timeoutSeconds)
                : Long.MAX_VALUE;

        Map<String, Object> createResponse = McpSdkRpcSupport.sendRequest(
                syncClient,
                "tools/call",
                McpTaskJsonRpc.buildTaskToolCallParams(toolName, arguments, DEFAULT_TASK_TTL_MS, meta));

        if (McpTaskJsonRpc.isDirectToolResult(createResponse)) {
            McpSchema.CallToolResult directResult = McpTaskJsonRpc.toCallToolResult(createResponse);
            if (Boolean.TRUE.equals(directResult.isError())) {
                LOG.warn("[MCP-TASK] tool={} returned direct error result: {}", toolName, directResult);
            } else {
                LOG.info("[MCP-TASK] tool={} returned direct CallToolResult", toolName);
            }
            return directResult;
        }

        McpTaskState task = McpTaskJsonRpc.parseTaskState(createResponse);
        LOG.info("[MCP-TASK] created taskId={}, status={}", task.taskId(), task.status());

        McpTaskInputContext.bind(inputHandler);
        // inputRequest keys already fulfilled via tasks/update; tracked across polls so
        // the same elicitation is not surfaced twice (spec: deduplicate inputRequests).
        Set<String> fulfilledKeys = new HashSet<>();
        try {
            while (!task.status().isTerminal()) {
                assertNotTimedOut(deadlineNanos, task.taskId());

                if (task.status() == McpTaskStatus.INPUT_REQUIRED) {
                    task = handleInputRequired(syncClient, task, inputHandler, fulfilledKeys, deadlineNanos);
                    continue;
                }

                sleep(task.pollIntervalMs());
                task = getTask(syncClient, task.taskId());
                LOG.debug("[MCP-TASK] taskId={} status={}", task.taskId(), task.status());
            }

            return fetchFinalResult(syncClient, task);
        } finally {
            McpTaskInputContext.clear();
        }
    }

    private static McpTaskState getTask(McpSyncClient syncClient, String taskId) {
        Map<String, Object> response = McpSdkRpcSupport.sendRequest(
                syncClient,
                "tasks/get",
                McpTaskJsonRpc.buildGetTaskParams(taskId));
        return McpTaskJsonRpc.parseTaskState(response);
    }

    /**
     * Handles {@code input_required}: surfaces the first outstanding elicitation to the
     * user via the input handler, then submits the response through {@code tasks/update}.
     * Falls back to the legacy {@code tasks/result} path when no spec-compliant
     * {@code inputRequests} is present (e.g. an older server that drives elicitation
     * server-side over the transport).
     */
    private static McpTaskState handleInputRequired(
            McpSyncClient syncClient,
            McpTaskState task,
            McpTaskInputHandler inputHandler,
            Set<String> fulfilledKeys,
            long deadlineNanos) throws Exception {
        assertNotTimedOut(deadlineNanos, task.taskId());

        McpTaskJsonRpc.InputRequestEntry elicitation =
                McpTaskJsonRpc.firstElicitationRequest(task.inputRequests());
        if (elicitation == null) {
            LOG.info("[MCP-TASK] taskId={} input_required without elicitation, "
                    + "falling back to tasks/result", task.taskId());
            return awaitTaskInteraction(syncClient, task.taskId(), deadlineNanos);
        }
        if (!fulfilledKeys.add(elicitation.key())) {
            // Already responded to this key in a prior poll; server re-sent the same
            // snapshot. Skip re-prompting and just re-poll.
            LOG.debug("[MCP-TASK] taskId={} inputRequest key={} already fulfilled, re-polling",
                    task.taskId(), elicitation.key());
            sleep(task.pollIntervalMs());
            return getTask(syncClient, task.taskId());
        }

        McpSchema.ElicitRequest elicitRequest = buildElicitRequest(elicitation, task);
        McpSchema.ElicitResult elicitResult = invokeInputHandler(inputHandler, elicitRequest, task.taskId());

        Map<String, Object> inputResponses = new LinkedHashMap<>();
        inputResponses.put(elicitation.key(),
                McpTaskJsonRpc.elicitResultToInputResponse(elicitResult));
        sendTaskUpdate(syncClient, task.taskId(), inputResponses);
        LOG.info("[MCP-TASK] taskId={} submitted tasks/update for key={}, action={}",
                task.taskId(), elicitation.key(),
                elicitResult != null && elicitResult.action() != null ? elicitResult.action() : "null");

        // Spec: the ack is eventually consistent; re-poll to observe the new status.
        return getTask(syncClient, task.taskId());
    }

    private static McpSchema.ElicitRequest buildElicitRequest(
            McpTaskJsonRpc.InputRequestEntry elicitation, McpTaskState task) {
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

    private static McpSchema.ElicitResult invokeInputHandler(
            McpTaskInputHandler inputHandler,
            McpSchema.ElicitRequest elicitRequest,
            String taskId) {
        if (inputHandler == null) {
            LOG.warn("[MCP-TASK] taskId={} input_required but no input handler bound; declining", taskId);
            return McpElicitSupport.decline();
        }
        try {
            return inputHandler.handle(elicitRequest);
        } catch (Exception error) {
            LOG.warn("[MCP-TASK] taskId={} input handler failed: {}", taskId, error.getMessage());
            return McpElicitSupport.decline();
        }
    }

    private static void sendTaskUpdate(McpSyncClient syncClient, String taskId, Map<String, Object> inputResponses) {
        // tasks/update returns an empty acknowledgement (a plain result), so a generic
        // sendRequest suffices; the ack map is not a CallToolResult.
        Map<String, Object> ack = McpSdkRpcSupport.sendRequest(
                syncClient,
                "tasks/update",
                McpTaskJsonRpc.buildTaskUpdateParams(taskId, inputResponses));
        LOG.debug("[MCP-TASK] tasks/update ack taskId={} ack={}", taskId, ack);
    }

    /**
     * Legacy fallback: opens {@code tasks/result} for servers that complete the
     * interaction server-side (the original mock protocol). Spec-compliant servers
     * do not implement {@code tasks/result}; the caller only reaches here when no
     * {@code inputRequests} elicitation was surfaced.
     */
    private static McpTaskState awaitTaskInteraction(
            McpSyncClient syncClient,
            String taskId,
            long deadlineNanos) throws Exception {
        assertNotTimedOut(deadlineNanos, taskId);
        McpSdkRpcSupport.sendToolResultRequest(
                syncClient,
                "tasks/result",
                McpTaskJsonRpc.buildTaskResultParams(taskId));
        return getTask(syncClient, taskId);
    }

    private static McpSchema.CallToolResult fetchFinalResult(McpSyncClient syncClient, McpTaskState task) {
        if (task.status() == McpTaskStatus.FAILED || task.status() == McpTaskStatus.CANCELLED) {
            String message = task.statusMessage() != null && !task.statusMessage().isBlank()
                    ? task.statusMessage()
                    : "MCP task " + task.status().value();
            return McpSchema.CallToolResult.builder()
                    .isError(true)
                    .addTextContent(message)
                    .build();
        }
        // Spec: the final CallToolResult is inlined in the task's `result` field on
        // `completed`, so no extra round-trip is needed.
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
        // No inlined result (older server); fall back to tasks/result.
        return McpSdkRpcSupport.sendToolResultRequest(
                syncClient,
                "tasks/result",
                McpTaskJsonRpc.buildTaskResultParams(task.taskId()));
    }

    private static void sleep(long pollIntervalMs) throws InterruptedException {
        Thread.sleep(Math.max(pollIntervalMs, 200L));
    }

    private static void assertNotTimedOut(long deadlineNanos, String taskId) {
        if (System.nanoTime() > deadlineNanos) {
            throw new IllegalStateException("Timed out waiting for MCP task " + taskId);
        }
    }
}
