/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.runner;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskPromptConfig;
import com.openjiuwen.core.duplexagent.async.input.McpPendingInputRegistry;
import com.openjiuwen.core.duplexagent.async.progress.McpAsyncTaskProgressDeliveryLatch;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.foundation.tool.mcp.task.McpElicitSupport;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskClientCapabilities;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskRpcSteps;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskState;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatus;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatusMessages;
import io.modelcontextprotocol.spec.McpSchema;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/**
 * Asynchronous MCP task runner: drives a task's lifecycle on a background
 * thread via the step-wise {@link McpClient} task RPC.
 * <p>
 * This does NOT block the calling (request) thread — the caller (McpTool.invoke)
 * returns a placeholder immediately and lets this loop run on a background executor.
 * <p>
 * Lifecycle:
 * <ul>
 *   <li>{@code WORKING} — publish a {@code working} progress event only when
 *       {@link McpTaskStatusMessages#shouldPublishWorkingProgress(String)} is true
 *       (i.e. after the server leaves the queued {@code statusMessage}); again after
 *       {@code INPUT_REQUIRED} is resolved; then sleep pollInterval and re-get.</li>
 *   <li>{@code INPUT_REQUIRED} — register pending; Path A (text JSON) first, Path B
 *       (tool-call via {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail#beforeToolCall}) fallback; collect
 *       {@code input_resp} from {@link McpPendingInputRegistry};
 *       submit via {@code tasks/update}. Path C (not implemented): virtual tool — see
 *       {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail}.</li>
 *   <li>{@code COMPLETED} — {@link McpAsyncTaskContext#complete} fires the
 *       terminal event (one last LLM round to phrase the conclusion + sink
 *       publish), task ends.</li>
 *   <li>{@code CANCELLED} — {@link McpAsyncTaskContext#cancelled}.</li>
 *   <li>{@code FAILED} — {@link McpAsyncTaskContext#fail}.</li>
 * </ul>
 */
public final class McpAsyncTaskRunner {

    private static final long MIN_POLL_MS = 200L;

    private McpAsyncTaskRunner() {
    }

    /**
     * Poll a task until terminal, driving input via LLM events. Blocks the
     * calling background thread; intended to run on the async executor.
     *
     * @param mcpClient    MCP client with step-wise task methods
     * @param initialTask  the task state returned by createTask (already created)
     * @param ctx          the async tool context (for input_resp round / complete / fail)
     * @param timeoutSeconds overall timeout in seconds (<= 0 = no timeout)
     */
    public static void pollUntilTerminal(
            McpTaskClientCapabilities mcpClient,
            McpTaskState initialTask,
            McpAsyncTaskContext ctx,
            float timeoutSeconds) {
        if (initialTask == null || ctx == null) {
            return;
        }
        long deadlineNanos = timeoutSeconds > 0
                ? System.nanoTime() + TimeUnit.SECONDS.toNanos((long) timeoutSeconds)
                : Long.MAX_VALUE;
        ctx.bindExecutorThread();

        McpTaskState task = initialTask;
        boolean workingProgressPublished = false;
        try {
            while (!task.status().isTerminal()) {
                assertNotTimedOut(deadlineNanos, task.taskId());

                if (task.status() == McpTaskStatus.INPUT_REQUIRED) {
                    task = handleInputRequired(mcpClient, task, ctx, deadlineNanos);
                    workingProgressPublished = false;
                    continue;
                }
                if (shouldPublishWorkingTransition(task, workingProgressPublished)) {
                    McpTaskState verified = mcpClient.getTask(task.taskId());
                    if (verified.status().isTerminal()) {
                        task = verified;
                        continue;
                    }
                    if (shouldPublishWorkingTransition(verified, workingProgressPublished)) {
                        publishWorkingNotification(ctx, verified);
                        workingProgressPublished = true;
                        task = verified;
                    }
                }
                sleep(task.pollIntervalMs());
                task = mcpClient.getTask(task.taskId());
                Loggers.AGENT.debug(
                        "[ASYNC-MCP] poll taskId={} status={} statusMessage={}",
                        task.taskId(), task.status(), task.statusMessage());
            }
            onTerminal(mcpClient, task, ctx);
        } catch (InterruptedException ie) {
            Thread.currentThread().interrupt();
            Loggers.AGENT.info("[ASYNC-MCP] interrupted taskId={}", task.taskId());
        } catch (Exception e) {
            Loggers.AGENT.error("[ASYNC-MCP] poll failed taskId={}: {}", task.taskId(), e.getMessage(), e);
            ctx.fail(e);
        }
    }

    private static McpTaskState handleInputRequired(
            McpTaskClientCapabilities mcpClient,
            McpTaskState task,
            McpAsyncTaskContext ctx,
            long deadlineNanos) throws Exception {
        assertNotTimedOut(deadlineNanos, task.taskId());

        if (!McpTaskRpcSteps.hasOutstandingElicitation(task)) {
            // No spec-compliant inputRequests; cannot route an async response.
            Loggers.AGENT.warn("[ASYNC-MCP] taskId={} input_required without elicitation; failing", task.taskId());
            ctx.fail(new IllegalStateException("input_required without elicitation entry"));
            return task;
        }

        McpSchema.ElicitRequest elicitRequest = McpTaskRpcSteps.buildElicitRequest(task);
        String elicitationKey = McpTaskRpcSteps.firstElicitationKey(task);
        String correlationId = UUID.randomUUID().toString();
        CompletableFuture<Map<String, Object>> responseFuture = new CompletableFuture<>();
        String sessionId = ctx.getSession() != null ? ctx.getSession().getSessionId() : null;
        String toolName = ctx.getAgentId();

        McpPendingInputRegistry.getInstance().register(
                new McpPendingInputRegistry.PendingMcpInput(
                        correlationId,
                        task.taskId(),
                        sessionId,
                        elicitationKey,
                        elicitRequest,
                        responseFuture));

        publishInputRequiredNotification(ctx, task.taskId(), correlationId, toolName, elicitRequest);
        ctx.markPendingInputCorrelation(correlationId);

        if (ctx.isDelegatedMode()) {
            Loggers.AGENT.info(
                    "[ASYNC-MCP] taskId={} delegated input_required, awaiting DA progress delivery, correlationId={}",
                    task.taskId(), correlationId);
            try {
                boolean delivered = McpAsyncTaskProgressDeliveryLatch.await(
                        task.taskId(),
                        RemoteDelegationProgressPayload.STAGE_INPUT_REQUIRED,
                        120_000);
                if (!delivered) {
                    Loggers.AGENT.warn(
                            "[ASYNC-MCP] taskId={} input_required progress delivery timeout, correlationId={}",
                            task.taskId(), correlationId);
                }
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
                ctx.fail(interrupted);
                throw new IllegalStateException("Interrupted awaiting MCP progress delivery", interrupted);
            }
            Loggers.AGENT.info(
                    "[ASYNC-MCP] taskId={} delegated input_required, awaiting SA resume, correlationId={}",
                    task.taskId(), correlationId);
            Optional<Map<String, Object>> contentOpt = awaitInputContent(
                    mcpClient, task.taskId(), correlationId, responseFuture, 300_000);
            McpPendingInputRegistry.getInstance().remove(correlationId);
            if (contentOpt.isEmpty()) {
                McpTaskState latest = mcpClient.getTask(task.taskId());
                if (latest.status().isTerminal()) {
                    return latest;
                }
                IllegalStateException error = new IllegalStateException(
                        "No input_resp from SA resume for MCP task " + task.taskId());
                ctx.fail(error);
                throw error;
            }
            Map<String, Object> elicitContent = buildElicitContent(contentOpt.get(), elicitRequest);
            McpSchema.ElicitResult result = McpSchema.ElicitResult.builder()
                    .message(McpSchema.ElicitResult.Action.ACCEPT)
                    .content(elicitContent)
                    .build();
            Map<String, Object> inputResponses = McpTaskRpcSteps.inputResponsesForElicitResult(task, result);
            return mcpClient.submitTaskResult(task.taskId(), inputResponses);
        }

        // Path A (preferred): pseudo-user event — LLM outputs text JSON input_resp.
        // Avoids invoking the originating MCP tool (e.g. uiagent_action/actionInfo schema conflict).
        McpAsyncTaskPromptConfig promptConfig = ctx.getPromptConfig();
        String promptA = McpAsyncTaskPromptBuilder.buildInputRequiredPrompt(
                promptConfig, elicitRequest, task.taskId(), correlationId);
        Loggers.AGENT.info("[ASYNC-MCP] taskId={} starting Path A input event, correlationId={}",
                task.taskId(), correlationId);
        // requestLlmRoundForInput 为同步实现（阻塞直到 controller.stream 消费完毕）。
        // 优点：(1) 实现简单，单线程顺序完成 register → LLM round → await，无需额外线程协调；
        //      (2) 顺序符合直觉：先走完输入收集（Path A round），再在 awaitInputContent
        //       中发现已取消则终止；避免「任务已 cancelled 仍继续索要 input_resp」。
        // 缺点：服务端 supersede cancel 在本 round 结束前无法感知，cancelled() 终态可能滞后。
        // TODO：publishInputRequiredNotification 可能已向 SSE 推送 stage=input_required；
        //       若 MCP task 在此阻塞期间被取消，尚缺机制中止进行中的 controller stream，
        //       并向前台发送撤回/关闭该 pending 输入框的通知。
        ctx.requestLlmRoundForInput(promptA, correlationId, elicitRequest);
        Optional<Map<String, Object>> contentOpt = awaitInputContent(
                mcpClient, task.taskId(), correlationId, responseFuture, 120_000);

        // Path B fallback: pseudo-user event — LLM tool-calls with input_resp in args.
        if (contentOpt.isEmpty()) {
            McpTaskState latest = mcpClient.getTask(task.taskId());
            if (latest.status().isTerminal()) {
                McpPendingInputRegistry.getInstance().remove(correlationId);
                return latest;
            }
            Loggers.AGENT.info("[ASYNC-MCP] taskId={} Path A incomplete, fallback Path B, correlationId={}",
                    task.taskId(), correlationId);
            String promptB = McpAsyncTaskPromptBuilder.buildInputRequiredPathBPrompt(
                    promptConfig, elicitRequest, task.taskId(), correlationId, toolName);
            ctx.requestLlmRoundForInputPathB(promptB, correlationId, toolName, elicitRequest);
            contentOpt = awaitInputContent(
                    mcpClient, task.taskId(), correlationId, responseFuture, 120_000);
        }

        McpPendingInputRegistry.getInstance().remove(correlationId);

        if (contentOpt.isEmpty()) {
            McpTaskState latest = mcpClient.getTask(task.taskId());
            if (latest.status().isTerminal()) {
                return latest;
            }
            Loggers.AGENT.warn("[ASYNC-MCP] taskId={} no input_resp from Path A or Path B", task.taskId());
            IllegalStateException error = new IllegalStateException(
                    "LLM did not produce input_resp for MCP task " + task.taskId());
            ctx.fail(error);
            throw error;
        }

        Map<String, Object> elicitContent = buildElicitContent(contentOpt.get(), elicitRequest);
        Loggers.AGENT.info("[ASYNC-MCP] taskId={} input via input_resp, key={}, contentKeys={}",
                task.taskId(), elicitationKey, elicitContent.keySet());

        McpSchema.ElicitResult result = McpElicitSupport.accept(elicitContent);
        Map<String, Object> inputResponses = McpTaskRpcSteps.inputResponsesForElicitResult(task, result);
        return mcpClient.submitTaskResult(task.taskId(), inputResponses);
    }

    private static Optional<Map<String, Object>> awaitInputContent(
            McpTaskClientCapabilities mcpClient,
            String mcpTaskId,
            String correlationId,
            CompletableFuture<Map<String, Object>> responseFuture,
            long timeoutMs) throws Exception {
        Optional<Map<String, Object>> completed =
                McpPendingInputRegistry.getInstance().getCompletedContent(correlationId);
        if (completed.isPresent()) {
            return completed;
        }
        long deadlineNanos = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMs);
        while (System.nanoTime() < deadlineNanos) {
            completed = McpPendingInputRegistry.getInstance().getCompletedContent(correlationId);
            if (completed.isPresent()) {
                return completed;
            }
            if (responseFuture.isDone()) {
                try {
                    Map<String, Object> content = responseFuture.getNow(null);
                    if (content != null && !content.isEmpty()) {
                        return Optional.of(content);
                    }
                } catch (Exception ignored) {
                    return McpPendingInputRegistry.getInstance().getCompletedContent(correlationId);
                }
            }
            McpTaskState taskState = mcpClient.getTask(mcpTaskId);
            if (taskState.status().isTerminal()) {
                McpPendingInputRegistry.getInstance().releaseByMcpTaskId(mcpTaskId);
                return Optional.empty();
            }
            long remainingMs = TimeUnit.NANOSECONDS.toMillis(deadlineNanos - System.nanoTime());
            if (remainingMs <= 0) {
                break;
            }
            Thread.sleep(Math.min(MIN_POLL_MS, remainingMs));
        }
        return McpPendingInputRegistry.getInstance().getCompletedContent(correlationId);
    }

    private static void publishInputRequiredNotification(
            McpAsyncTaskContext ctx,
            String mcpTaskId,
            String correlationId,
            String toolName,
            McpSchema.ElicitRequest elicitRequest) {
        if (ctx == null) {
            return;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("stage", "input_required");
        payload.put("mcp_task_id", mcpTaskId);
        payload.put("correlation_id", correlationId);
        payload.put("tool_name", toolName);
        payload.put("message", elicitRequest != null && elicitRequest.message() != null
                ? elicitRequest.message()
                : "MCP task requires input");
        payload.put("requestedSchema", McpElicitSupport.requestedSchema(elicitRequest));
        ctx.reportProgress(payload);
    }

    private static boolean shouldPublishWorkingTransition(
            McpTaskState task,
            boolean workingProgressPublished) {
        if (task == null || task.status() != McpTaskStatus.WORKING || workingProgressPublished) {
            return false;
        }
        return McpTaskStatusMessages.shouldPublishWorkingProgress(task.statusMessage());
    }

    private static void publishWorkingNotification(McpAsyncTaskContext ctx, McpTaskState task) {
        if (ctx == null || task == null) {
            return;
        }
        String message = task.statusMessage() != null && !task.statusMessage().isBlank()
                ? task.statusMessage()
                : "MCP task is in progress";
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("stage", "working");
        payload.put("mcp_task_id", task.taskId());
        payload.put("tool_name", ctx.getAgentId());
        payload.put("message", message);
        Loggers.AGENT.info("[ASYNC-MCP] taskId={} working transition", task.taskId());
        ctx.reportProgress(payload);
    }

    private static Map<String, Object> buildElicitContent(
            Map<String, Object> content, McpSchema.ElicitRequest elicitRequest) {
        if (content == null || content.isEmpty()) {
            return Map.of();
        }
        Map<String, Object> result = new LinkedHashMap<>(content);
        result.putIfAbsent("text", content.values().stream().findFirst().map(String::valueOf).orElse(""));
        return result;
    }

    private static void onTerminal(
            McpTaskClientCapabilities mcpClient,
            McpTaskState task,
            McpAsyncTaskContext ctx) {
        if (task.status() == McpTaskStatus.COMPLETED) {
            try {
                McpSchema.CallToolResult finalResult = mcpClient.fetchFinalResult(task.taskId());
                String text = extractResultText(finalResult);
                Loggers.AGENT.info("[ASYNC-MCP] taskId={} completed, firing terminal event", task.taskId());
                // complete() fires one last LLM round (the "end event") and publishes
                // the reply via the async SSE channel.
                ctx.complete(text);
            } catch (Exception e) {
                Loggers.AGENT.error("[ASYNC-MCP] fetchFinalResult/complete failed taskId={}: {}",
                        task.taskId(), e.getMessage());
                ctx.fail(e);
            }
        } else if (task.status() == McpTaskStatus.CANCELLED) {
            String message = task.statusMessage() != null && !task.statusMessage().isBlank()
                    ? task.statusMessage()
                    : "MCP task cancelled";
            Loggers.AGENT.info("[ASYNC-MCP] taskId={} cancelled, firing terminal event", task.taskId());
            ctx.cancelled(message);
        } else {
            String message = task.statusMessage() != null && !task.statusMessage().isBlank()
                    ? task.statusMessage()
                    : "MCP task " + task.status().value();
            Loggers.AGENT.info("[ASYNC-MCP] taskId={} terminal status={}", task.taskId(), task.status());
            ctx.fail(new IllegalStateException(message));
        }
    }

    private static String extractResultText(McpSchema.CallToolResult result) {
        if (result == null || result.content() == null || result.content().isEmpty()) {
            return "";
        }
        StringBuilder sb = new StringBuilder();
        for (Object item : result.content()) {
            if (item instanceof McpSchema.Content content) {
                if (content instanceof McpSchema.TextContent text) {
                    sb.append(text.text());
                } else {
                    sb.append(content.getClass().getSimpleName());
                }
            } else {
                sb.append(String.valueOf(item));
            }
        }
        return sb.toString();
    }

    private static void sleep(long pollIntervalMs) throws InterruptedException {
        Thread.sleep(Math.max(pollIntervalMs, MIN_POLL_MS));
    }

    private static void assertNotTimedOut(long deadlineNanos, String taskId) {
        if (System.nanoTime() > deadlineNanos) {
            throw new IllegalStateException("Timed out waiting for MCP task " + taskId);
        }
    }
}
