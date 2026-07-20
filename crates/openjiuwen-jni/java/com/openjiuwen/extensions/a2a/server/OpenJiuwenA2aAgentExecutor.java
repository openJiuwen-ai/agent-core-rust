/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import org.a2aproject.sdk.server.ServerCallContext;
import org.a2aproject.sdk.server.agentexecution.AgentExecutor;
import org.a2aproject.sdk.server.agentexecution.RequestContext;
import org.a2aproject.sdk.server.tasks.AgentEmitter;
import org.a2aproject.sdk.spec.A2AError;
import org.a2aproject.sdk.spec.InternalError;
import org.a2aproject.sdk.spec.Message;
import org.a2aproject.sdk.spec.Part;
import org.a2aproject.sdk.spec.Task;
import org.a2aproject.sdk.spec.TextPart;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import com.openjiuwen.extensions.a2a.common.A2aTimingLog;
import com.openjiuwen.core.singleagent.delegation.DeferredA2aHandoffSettle;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * SDK {@link AgentExecutor} backed by an openJiuwen {@link A2aAgentHandler}.
 * <p>
 * Streaming settle rules (per A2A task, independent of sticky-session siblings):
 * <ul>
 *   <li>{@code input_required} → {@link AgentEmitter#requiresInput}</li>
 *   <li>{@code answer} / {@code error} / {@code interrupted} → {@link AgentEmitter#complete}</li>
 *   <li>{@code background_delegation_handoff} → ignored (host quit; do not close this A2A task)</li>
 * </ul>
 * Mid-stream artifacts alone never force COMPLETE, and a finished stream never falls back to a
 * second blocking {@code invoke} (that race produced empty COMPLETED while another React still
 * owed {@code input_required} on the same sticky session).
 */
public class OpenJiuwenA2aAgentExecutor implements AgentExecutor {

    private static final Logger LOG = LoggerFactory.getLogger(OpenJiuwenA2aAgentExecutor.class);

    private final A2aAgentHandler handler;

    public OpenJiuwenA2aAgentExecutor(A2aAgentHandler handler) {
        if (handler == null) {
            throw new IllegalArgumentException("A2aAgentHandler is required");
        }
        this.handler = handler;
    }

    @Override
    public void execute(RequestContext context, AgentEmitter emitter) throws A2AError {
        String taskId = context.getTaskId();
        A2aTimingLog.Span timing = A2aTimingLog.serverSpan(taskId);
        timing.mark("executor_start");
        try {
            Message requestMessage = context.getMessage();
            if (requestMessage == null) {
                emitter.fail(new InternalError("A2A request message is required"));
                return;
            }
            A2aRequestContext requestContext = buildRequestContext(requestMessage, context);
            Map<String, Object> inputs = ServerMessageConvertUtil.messageToInputs(requestMessage);
            logTask(context, requestMessage);
            if (isStreamingRequest(context)) {
                processStreaming(inputs, requestContext, emitter, timing);
            } else {
                processBlocking(inputs, requestContext, emitter, timing);
            }
            timing.complete("executor_complete");
            LOG.info("[{}] Agent execution completed successfully", context.getTaskId());
        } catch (Exception e) {
            timing.mark("executor_failed");
            LOG.error("[{}] Agent execution failed", context.getTaskId(), e);
            emitter.fail(new InternalError("Agent execution failed: " + e.getMessage()));
        }
    }

    @Override
    public void cancel(RequestContext context, AgentEmitter emitter) throws A2AError {
        try {
            emitter.cancel();
            String taskId = emitter.getTaskId();
            if (taskId != null) {
                handler.cancel(taskId);
            }
        } catch (Exception e) {
            LOG.error("[{}] Error while cancelling task", context.getTaskId(), e);
        }
    }

    private void processBlocking(
            Map<String, Object> inputs, A2aRequestContext requestContext, AgentEmitter emitter,
            A2aTimingLog.Span timing)
            throws Exception {
        timing.mark("handler_invoke_start");
        Map<String, Object> result = handler.invoke(inputs, requestContext);
        timing.mark("handler_invoke_complete");
        LOG.info("[A2A-DEBUG] handler result keys={}", result == null ? null : result.keySet());
        Object resultType = result != null ? result.get("result_type") : null;
        if (isNonSettlingResultType(resultType)) {
            LOG.warn(
                    "[{}] Blocking invoke returned non-settling resultType={}; not completing A2A task",
                    emitter.getTaskId(),
                    resultType);
            return;
        }
        if (isInputRequiredType(resultType)) {
            Object output = result.get("output");
            if (output == null || String.valueOf(output).isBlank()) {
                output = result.get("response");
            }
            Message prompt = ServerMessageConvertUtil.resultToMessage(
                    result, emitter.getTaskId(), emitter.getContextId());
            emitter.requiresInput(prompt);
            return;
        }
        Object output = result != null ? result.get("output") : null;
        if (output == null && result != null) {
            output = result.get("response");
        }
        LOG.info("[A2A-DEBUG] handler output preview={}", previewOutput(output));
        Message response = ServerMessageConvertUtil.resultToMessage(
                result, emitter.getTaskId(), emitter.getContextId());
        emitter.complete(response);
    }

    private static String previewOutput(Object output) {
        if (output == null) {
            return "<null>";
        }
        String text = String.valueOf(output);
        return text.length() <= 120 ? text : text.substring(0, 120) + "...";
    }

    private void processStreaming(
            Map<String, Object> inputs,
            A2aRequestContext requestContext,
            AgentEmitter emitter,
            A2aTimingLog.Span timing)
            throws Exception {
        emitter.startWork();
        timing.mark("handler_stream_start");

        Iterator<Map<String, Object>> stream = handler.stream(inputs, requestContext);
        String artifactId = UUID.randomUUID().toString();
        AtomicBoolean firstArtifact = new AtomicBoolean(true);
        AtomicBoolean firstChunkLogged = new AtomicBoolean();
        AtomicInteger chunkCounter = new AtomicInteger();
        StringBuilder accumulatedText = new StringBuilder();
        Map<String, Object> lastMetadata = null;
        Map<String, Object> lastSettlingChunk = null;
        Object lastResultType = null;
        boolean publishedArtifact = false;
        boolean sawInputRequired = false;

        try {
            while (stream.hasNext()) {
                Map<String, Object> chunk = stream.next();
                int chunkIndex = chunkCounter.incrementAndGet();
                Object resultType = chunk.get("result_type");
                lastResultType = resultType;
                if (firstChunkLogged.compareAndSet(false, true)) {
                    timing.mark("handler_first_chunk", A2aTimingLog.extra(Map.of(
                            "chunkIndex", chunkIndex,
                            "resultType", chunk.getOrDefault("result_type", ""))));
                }
                if (isSettlingCompleteType(resultType)) {
                    lastSettlingChunk = chunk;
                }
                // Agent force-finished with input_required: suspend the task (non-terminal)
                // so the client can resume with a follow-up message on the same task id.
                if (isInputRequiredType(resultType)) {
                    sawInputRequired = true;
                    String promptText = String.valueOf(chunk.getOrDefault("output", ""));
                    if (promptText.isBlank()) {
                        promptText = String.valueOf(chunk.getOrDefault("response", ""));
                    }
                    Message prompt = buildAccumulatedMessage(
                            promptText,
                            chunkMetadata(chunk),
                            emitter.getTaskId(),
                            emitter.getContextId());
                    LOG.info("[{}] Agent suspended for user input", emitter.getTaskId());
                    timing.mark("handler_input_required", A2aTimingLog.extra("chunkCount", chunkCounter.get()));
                    emitter.requiresInput(prompt);
                    return;
                }
                // Supersede / U*d handoff is not a per-A2A-task settle — keep consuming so
                // postRun can run, but do not complete the emitter on this chunk alone.
                if (isNonSettlingResultType(resultType)) {
                    LOG.info(
                            "[{}] Ignoring non-settling stream chunk resultType={} (A2A task stays open until "
                                    + "answer/input_required)",
                            emitter.getTaskId(),
                            resultType);
                    continue;
                }
                if (chunk.get("metadata") instanceof Map<?, ?> metadata) {
                    lastMetadata = copyMetadata(metadata);
                }
                List<Part<?>> parts = ServerMessageConvertUtil.resultToParts(chunk);
                if (hasNonBlankText(parts)) {
                    appendTextFromParts(accumulatedText, parts);
                    emitter.addArtifact(
                            parts,
                            artifactId,
                            "agent-response",
                            chunkMetadata(chunk),
                            !firstArtifact.getAndSet(false),
                            false);
                    publishedArtifact = true;
                }
            }

            // True settle only: answer/error (input_required already returned above).
            // Prefer the settling chunk body (force-finish answer) over mid-flight status
            // artifacts (e.g. "▶ 调用 search_poi"); otherwise deferred COMPLETE looks hollow
            // on the SA client merger.
            if (lastSettlingChunk != null && isSettlingCompleteType(lastSettlingChunk.get("result_type"))) {
                String settleText = firstNonBlankText(
                        lastSettlingChunk.get("output"),
                        lastSettlingChunk.get("response"));
                Message response;
                if (settleText != null) {
                    LOG.info(
                            "[{}] Streaming settling with force-finish body (resultType={}, bodyLen={})",
                            emitter.getTaskId(),
                            lastSettlingChunk.get("result_type"),
                            settleText.length());
                    response = buildAccumulatedMessage(
                            settleText,
                            chunkMetadata(lastSettlingChunk),
                            emitter.getTaskId(),
                            emitter.getContextId());
                } else if (publishedArtifact && accumulatedText.length() > 0) {
                    LOG.info(
                            "[A2A-DEBUG] streaming accumulated output preview={}",
                            previewOutput(accumulatedText.toString()));
                    response = buildAccumulatedMessage(
                            accumulatedText.toString(),
                            lastMetadata,
                            emitter.getTaskId(),
                            emitter.getContextId());
                } else {
                    LOG.info(
                            "[{}] Streaming settling result without artifact (resultType={})",
                            emitter.getTaskId(),
                            lastSettlingChunk.get("result_type"));
                    response = ServerMessageConvertUtil.resultToMessage(
                            lastSettlingChunk,
                            emitter.getTaskId(),
                            emitter.getContextId());
                }
                timing.mark("handler_stream_complete", A2aTimingLog.extra("chunkCount", chunkCounter.get()));
                emitter.complete(response);
                return;
            }

            LOG.warn(
                    "[{}] Stream ended without settling terminal (lastResultType={}, publishedArtifact={}, "
                            + "sawInputRequired={}); checking deferred U*d settle",
                    emitter.getTaskId(),
                    lastResultType,
                    publishedArtifact,
                    sawInputRequired);
            timing.mark("handler_stream_non_settling", A2aTimingLog.extra(Map.of(
                    "chunkCount", chunkCounter.get(),
                    "lastResultType", lastResultType != null ? String.valueOf(lastResultType) : "")));
            if (tryCompleteFromDeferredHandoffSettle(emitter, timing)) {
                return;
            }
            LOG.warn(
                    "[{}] Leaving A2A task open (no COMPLETE / no blocking re-invoke)",
                    emitter.getTaskId());
        } finally {
            // Drain remaining stream chunks so Runner wrapStreamingIterator can run postRun
            // (Redis checkpoint save) even when we suspend early on input_required.
            int drained = drainRemainingStream(stream);
            if (drained > 0) {
                LOG.info("[{}] Drained {} remaining stream chunk(s) after early suspend",
                        emitter.getTaskId(), drained);
            }
        }
    }

    /**
     * Silently consume any unconsumed handler stream chunks.
     *
     * @return number of chunks drained
     */
    static int drainRemainingStream(Iterator<Map<String, Object>> stream) {
        int drained = 0;
        while (stream.hasNext()) {
            stream.next();
            drained++;
        }
        return drained;
    }

    /**
     * After a superseded host exits with {@code background_delegation_handoff}, wait for the DA
     * U*d → A*d result registered under this A2A task id and settle with that payload.
     *
     * @return true when the emitter was settled from the deferred result
     */
    private boolean tryCompleteFromDeferredHandoffSettle(AgentEmitter emitter, A2aTimingLog.Span timing) {
        String a2aTaskId = emitter != null ? emitter.getTaskId() : null;
        if (!DeferredA2aHandoffSettle.hasPending(a2aTaskId)) {
            return false;
        }
        long timeoutSeconds = resolveDeferredHandoffTimeoutSeconds();
        while (DeferredA2aHandoffSettle.hasPending(a2aTaskId)) {
            LOG.info(
                    "[{}] Waiting up to {}s for deferred handoff settle",
                    a2aTaskId,
                    timeoutSeconds);
            Map<String, Object> settled = DeferredA2aHandoffSettle.await(
                    a2aTaskId, timeoutSeconds, TimeUnit.SECONDS);
            if (settled == null || settled.isEmpty()) {
                return false;
            }
            Object resultType = settled.get("result_type");
            if (DeferredA2aHandoffSettle.isDelegationProgressType(resultType)) {
                publishDeferredProgressArtifact(emitter, settled, timing);
                DeferredA2aHandoffSettle.register(a2aTaskId);
                continue;
            }
            if (isInputRequiredType(resultType)) {
                String promptText = resolveInputRequiredPromptText(settled);
                Map<String, Object> metadata = settleInputRequiredMetadata(settled);
                publishInputRequiredArtifact(emitter, promptText, metadata);
                Message prompt = buildAccumulatedMessage(
                        promptText,
                        metadata,
                        emitter.getTaskId(),
                        emitter.getContextId());
                timing.mark("handler_deferred_input_required");
                emitter.requiresInput(prompt);
                return true;
            }
            if (!isSettlingCompleteType(resultType)) {
                LOG.info(
                        "[{}] Deferred handoff settle ignored non-terminal resultType={}",
                        a2aTaskId,
                        resultType);
                return false;
            }
            Message response = ServerMessageConvertUtil.resultToMessage(
                    settled, emitter.getTaskId(), emitter.getContextId());
            timing.mark("handler_deferred_complete");
            LOG.info(
                    "[{}] Completing A2A from deferred handoff resultType={}",
                    a2aTaskId,
                    resultType);
            emitter.complete(response);
            return true;
        }
        return false;
    }

    private static void publishDeferredProgressArtifact(
            AgentEmitter emitter,
            Map<String, Object> settled,
            A2aTimingLog.Span timing) {
        List<Part<?>> parts = ServerMessageConvertUtil.resultToParts(settled);
        if (!hasNonBlankText(parts)) {
            String output = firstNonBlankText(settled.get("output"), settled.get("response"));
            if (output != null) {
                parts = List.of(new TextPart(output));
            }
        }
        if (hasNonBlankText(parts)) {
            emitter.addArtifact(
                    parts,
                    UUID.randomUUID().toString(),
                    "agent-response",
                    delegationProgressMetadata(settled),
                    false,
                    false);
        }
        timing.mark("handler_deferred_progress", A2aTimingLog.extra(
                "stage", resolveProgressStage(settled)));
        LOG.info(
                "[{}] Published deferred delegation_progress artifact stage={}",
                emitter.getTaskId(),
                resolveProgressStage(settled));
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> delegationProgressMetadata(Map<String, Object> settled) {
        Map<String, Object> metadata = new LinkedHashMap<>(chunkMetadata(settled));
        metadata.put("result_type", DeferredA2aHandoffSettle.RESULT_TYPE_DELEGATION_PROGRESS);
        Object meta = settled.get("_meta");
        if (meta instanceof Map<?, ?> metaMap) {
            metaMap.forEach((key, value) -> metadata.put(String.valueOf(key), value));
        }
        String stage = resolveProgressStage(settled);
        if (stage != null && !stage.isBlank()) {
            metadata.putIfAbsent("stage", stage);
        }
        return metadata;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> settleInputRequiredMetadata(Map<String, Object> settled) {
        Map<String, Object> metadata = new LinkedHashMap<>(chunkMetadata(settled));
        metadata.put("result_type", "input_required");
        Object meta = settled.get("_meta");
        if (meta instanceof Map<?, ?> metaMap) {
            metaMap.forEach((key, value) -> metadata.put(String.valueOf(key), value));
        }
        String stage = resolveProgressStage(settled);
        if (stage != null && !stage.isBlank()) {
            metadata.putIfAbsent("stage", stage);
        }
        return metadata;
    }

    private static String resolveInputRequiredPromptText(Map<String, Object> settled) {
        String fromMeta = extractSettledMetaMessage(settled);
        if (fromMeta != null && !fromMeta.isBlank()) {
            return fromMeta.trim();
        }
        String output = firstNonBlankText(settled.get("output"), settled.get("response"));
        return output != null ? output : "";
    }

    @SuppressWarnings("unchecked")
    private static String extractSettledMetaMessage(Map<String, Object> settled) {
        Object meta = settled.get("_meta");
        if (!(meta instanceof Map<?, ?> metaMap)) {
            return null;
        }
        Object message = ((Map<String, Object>) metaMap).get("message");
        if (message == null) {
            return null;
        }
        String text = String.valueOf(message).trim();
        return text.isEmpty() ? null : text;
    }

    private static void publishInputRequiredArtifact(
            AgentEmitter emitter,
            String text,
            Map<String, Object> metadata) {
        if (text == null || text.isBlank()) {
            return;
        }
        emitter.addArtifact(
                List.of(new TextPart(text)),
                UUID.randomUUID().toString(),
                "agent-response",
                metadata,
                false,
                false);
    }

    @SuppressWarnings("unchecked")
    private static String resolveProgressStage(Map<String, Object> settled) {
        Object meta = settled.get("_meta");
        if (meta instanceof Map<?, ?> metaMap) {
            Object stage = metaMap.get("stage");
            if (stage != null && !String.valueOf(stage).isBlank()) {
                return String.valueOf(stage).trim();
            }
        }
        return null;
    }

    static long resolveDeferredHandoffTimeoutSeconds() {
        return DeferredA2aHandoffSettle.resolveDeferredHandoffTimeoutSeconds();
    }

    private static String firstNonBlankText(Object... values) {
        if (values == null) {
            return null;
        }
        for (Object value : values) {
            if (value == null) {
                continue;
            }
            String text = String.valueOf(value).trim();
            if (!text.isBlank()) {
                return text;
            }
        }
        return null;
    }

    private static Message buildAccumulatedMessage(
            String accumulatedText, Map<String, Object> metadata, String taskId, String contextId) {
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("output", accumulatedText);
        if (metadata != null && !metadata.isEmpty()) {
            result.put("metadata", metadata);
        }
        return ServerMessageConvertUtil.resultToMessage(result, taskId, contextId);
    }

    private static void appendTextFromParts(StringBuilder accumulatedText, List<Part<?>> parts) {
        for (Part<?> part : parts) {
            if (part instanceof TextPart textPart) {
                String text = textPart.text();
                if (text != null && !text.isBlank() && !isInternalAgentStreamEventText(text)) {
                    accumulatedText.append(text);
                }
            }
        }
    }

    private static Map<String, Object> chunkMetadata(Map<String, Object> chunk) {
        if (chunk.get("metadata") instanceof Map<?, ?> metadata) {
            return copyMetadata(metadata);
        }
        return Map.of();
    }

    private static Map<String, Object> copyMetadata(Map<?, ?> metadata) {
        Map<String, Object> copy = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : metadata.entrySet()) {
            copy.put(String.valueOf(entry.getKey()), entry.getValue());
        }
        return copy;
    }

    private static boolean isInternalAgentStreamEventText(String text) {
        return text != null && text.startsWith("AgentStreamEvent{");
    }

    /**
     * Result types that may {@link AgentEmitter#complete} this A2A task. Host supersede /
     * {@code background_delegation_handoff} must not close the channel — sticky-session siblings
     * may still owe {@code input_required} / a real answer on the same task binding.
     */
    static boolean isSettlingCompleteType(Object resultType) {
        if (resultType == null) {
            return false;
        }
        String normalized = String.valueOf(resultType).trim();
        return "answer".equalsIgnoreCase(normalized)
                || "error".equalsIgnoreCase(normalized)
                || "interrupted".equalsIgnoreCase(normalized);
    }

    static boolean isInputRequiredType(Object resultType) {
        return resultType != null && "input_required".equalsIgnoreCase(String.valueOf(resultType).trim());
    }

    static boolean isDelegationProgressType(Object resultType) {
        return DeferredA2aHandoffSettle.isDelegationProgressType(resultType);
    }

    /** Pseudo-terminals that end a React host but must not settle the A2A task. */
    static boolean isNonSettlingResultType(Object resultType) {
        if (resultType == null) {
            return false;
        }
        String normalized = String.valueOf(resultType).trim();
        return "background_delegation_handoff".equalsIgnoreCase(normalized);
    }

    private static boolean hasNonBlankText(List<Part<?>> parts) {
        for (Part<?> part : parts) {
            if (part instanceof TextPart textPart) {
                String text = textPart.text();
                if (text != null && !text.isBlank() && !isInternalAgentStreamEventText(text)) {
                    return true;
                }
            }
        }
        return false;
    }

    private static void logTask(RequestContext context, Message requestMessage) {
        Task task = context.getTask();
        if (task == null) {
            String taskId = requestMessage.taskId() != null
                    ? requestMessage.taskId()
                    : UUID.randomUUID().toString();
            LOG.info("[{}] Created new task.", taskId);
        } else {
            LOG.info("[{}] Using existing task.", task.id());
        }
    }

    private static boolean isStreamingRequest(RequestContext context) {
        ServerCallContext callContext = context.getCallContext();
        if (callContext == null || callContext.getState() == null) {
            return false;
        }
        Object streaming = callContext.getState().get(A2aServerConstants.ContextKeys.IS_STREAM_KEY);
        return Boolean.TRUE.equals(streaming);
    }

    private static A2aRequestContext buildRequestContext(Message message, RequestContext context) {
        return A2aRequestContext.builder()
                .taskId(context.getTaskId())
                .sessionId(message.contextId())
                .metadata(message.metadata() != null ? message.metadata() : Map.of())
                .build();
    }
}
