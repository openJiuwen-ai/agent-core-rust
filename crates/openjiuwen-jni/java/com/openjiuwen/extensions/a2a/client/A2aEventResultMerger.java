/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.extensions.a2a.common.A2ATransformer;
import com.openjiuwen.extensions.a2a.common.A2aMapUtils;
import com.openjiuwen.core.singleagent.delegation.DeferredA2aHandoffSettle;
import com.openjiuwen.core.singleagent.delegation.RemoteDelegationProgressPayload;

import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Merges raw A2A SDK transport events into a single openJiuwen agent result map.
 */
public final class A2aEventResultMerger {

    private A2aEventResultMerger() {
    }

    public static Map<String, Object> merge(List<Map<String, Object>> events) {
        if (events.isEmpty()) {
            return A2ATransformer.fromA2aResponse(new Object());
        }
        // Artifact-aware path first: POI / notify text usually rides on artifact_update while
        // input-required status may have an empty prompt. Early input-required-only merge used
        // to drop that streamed body and leave U* with a status shell.
        boolean hasArtifactUpdates = events.stream().anyMatch(event -> event.containsKey("artifact_update"));
        if (hasArtifactUpdates) {
            return mergeStreamingArtifactEvents(events);
        }
        Map<String, Object> inputRequired = mergeInputRequiredOnly(events);
        if (inputRequired != null) {
            return inputRequired;
        }
        StringBuilder textBuilder = new StringBuilder();
        Map<String, Object> latest = null;
        for (Map<String, Object> event : events) {
            Map<String, Object> partial = A2ATransformer.fromA2aResponse(event);
            latest = partial;
            appendExtractedText(textBuilder, partial);
        }
        String mergedText = textBuilder.toString().trim();
        if (!mergedText.isBlank()) {
            Map<String, Object> merged = new LinkedHashMap<>();
            if (latest != null) {
                merged.putAll(latest);
            }
            merged.put("output", mergedText);
            merged.put("result_type", "answer");
            return merged;
        }
        Map<String, Object> selected = selectResponseEvent(events);
        return selected == null
                ? A2ATransformer.fromA2aResponse(new Object())
                : A2ATransformer.fromA2aResponse(selected);
    }

    private static Map<String, Object> mergeInputRequiredOnly(List<Map<String, Object>> events) {
        Map<String, Object> latestEnvelope = null;
        Map<String, Object> inputRequiredStatus = null;
        for (Map<String, Object> event : events) {
            if (event.containsKey("status_update")) {
                Map<String, Object> status = extractStatusFromUpdate(event.get("status_update"));
                if (status != null && isInputRequiredStatus(status)) {
                    inputRequiredStatus = preferRicherStatus(inputRequiredStatus, status);
                }
            }
            if (event.containsKey("task")) {
                latestEnvelope = A2ATransformer.fromA2aResponse(event);
                Map<String, Object> status = extractTaskStatus(event.get("task"));
                if (status != null && isInputRequiredStatus(status)) {
                    inputRequiredStatus = preferRicherStatus(inputRequiredStatus, status);
                }
            }
        }
        if (inputRequiredStatus == null) {
            return null;
        }
        Map<String, Object> merged = new LinkedHashMap<>();
        if (latestEnvelope != null) {
            merged.putAll(latestEnvelope);
        }
        merged.put("status", "input-required");
        merged.put("result_type", "input_required");
        String prompt = resolveInputRequiredPrompt(events);
        if (prompt != null && !prompt.isBlank()) {
            merged.put("output", prompt);
        }
        String taskId = resolveTaskId(events, latestEnvelope, inputRequiredStatus);
        if (taskId != null && !taskId.isBlank()) {
            merged.put("task_id", taskId);
        }
        return merged;
    }

    private static Map<String, Object> mergeStreamingArtifactEvents(List<Map<String, Object>> events) {
        StringBuilder textBuilder = new StringBuilder();
        Map<String, Object> latestEnvelope = null;
        Map<String, Object> inputRequiredStatus = null;
        for (Map<String, Object> event : events) {
            if (event.containsKey("artifact_update")) {
                Map<String, Object> partial = A2ATransformer.fromA2aResponse(event);
                latestEnvelope = partial;
                if (!isWorkingDelegationArtifactUpdate(event)) {
                    appendArtifactText(textBuilder, partial);
                }
                continue;
            }
            if (event.containsKey("status_update")) {
                Map<String, Object> status = extractStatusFromUpdate(event.get("status_update"));
                if (status != null && isInputRequiredStatus(status)) {
                    inputRequiredStatus = preferRicherStatus(inputRequiredStatus, status);
                }
            }
            if (event.containsKey("task")) {
                latestEnvelope = A2ATransformer.fromA2aResponse(event);
                Map<String, Object> status = extractTaskStatus(event.get("task"));
                if (status != null && isInputRequiredStatus(status)) {
                    inputRequiredStatus = preferRicherStatus(inputRequiredStatus, status);
                }
            }
        }
        String mergedText = textBuilder.toString().trim();
        Map<String, Object> merged = new LinkedHashMap<>();
        if (latestEnvelope != null) {
            merged.putAll(latestEnvelope);
        }
        // Remote agent suspended with input-required: surface the prompt instead of masking
        // it as a completed answer. Caller (SA) treats this as a final answer to the user;
        // a follow-up turn with the user's reply resumes the conversation via conversation_id.
        if (inputRequiredStatus != null) {
            merged.put("status", "input-required");
            merged.put("result_type", "input_required");
            String prompt = resolveInputRequiredPrompt(events);
            String output = preferInputRequiredOutput(prompt, mergedText);
            if (output != null && !output.isBlank()) {
                merged.put("output", output);
            }
            String taskId = resolveTaskId(events, latestEnvelope, inputRequiredStatus);
            if (taskId != null && !taskId.isBlank()) {
                merged.put("task_id", taskId);
            }
            return merged;
        }
        merged.put("status", "completed");
        merged.put("result_type", "answer");
        // Mid-flight artifacts (e.g. "▶ 调用 search_poi") must not overwrite the terminal COMPLETE
        // settle body (U*d notify_sa_msg / deferred handoff answer). A2ATransformer puts settle
        // text into artifacts / status.message — not a top-level "output" field.
        String completedPrompt = resolveCompletedStatusPrompt(events);
        String fromEnvelope = extractEnvelopeText(latestEnvelope);
        String settleBody = preferLongerText(completedPrompt, fromEnvelope);
        String output = preferCompletedSettleBody(mergedText, settleBody);
        if (output != null && !output.isBlank()) {
            merged.put("output", output);
        }
        return merged;
    }

    private static String resolveCompletedStatusPrompt(List<Map<String, Object>> events) {
        String best = null;
        for (Map<String, Object> event : events) {
            if (event.get("status_update") instanceof Map<?, ?> statusUpdateRaw) {
                Map<String, Object> statusUpdate = A2aMapUtils.stringifyKeys(statusUpdateRaw);
                Map<String, Object> status = extractStatusFromUpdate(statusUpdate);
                boolean terminal = Boolean.TRUE.equals(statusUpdate.get("final"))
                        || (status != null && isCompletedStatus(status));
                if (status != null && terminal) {
                    best = preferLongerText(best, extractStatusMessageText(status));
                }
            }
            if (event.containsKey("task")) {
                Map<String, Object> status = extractTaskStatus(event.get("task"));
                if (status != null && isCompletedStatus(status)) {
                    best = preferLongerText(best, extractStatusMessageText(status));
                }
            }
        }
        return best;
    }

    /**
     * Prefer a real COMPLETE settle body over mid-flight display-status artifacts.
     */
    static String preferCompletedSettleBody(String midFlightArtifacts, String settleBody) {
        if (settleBody != null && !settleBody.isBlank() && !isDisplayStatusNoise(settleBody)) {
            return settleBody.trim();
        }
        return preferLongerText(midFlightArtifacts, settleBody);
    }

    /** Mid-flight tool status lines like {@code ▶ 调用 search_poi} — not the settle answer. */
    static boolean isDisplayStatusNoise(String text) {
        if (text == null || text.isBlank()) {
            return true;
        }
        String trimmed = text.trim();
        if (trimmed.startsWith("▶ 调用") || trimmed.startsWith("▶调用")) {
            // Pure status line (optionally with blank lines) — no POI/list body.
            String withoutStatus = trimmed.replaceAll("(?m)^▶\\s*调用[^\\n]*\\n?", "").trim();
            return withoutStatus.isBlank();
        }
        return false;
    }

    private static String extractEnvelopeText(Map<String, Object> envelope) {
        if (envelope == null || envelope.isEmpty()) {
            return null;
        }
        Object output = envelope.get("output");
        if (output != null && !String.valueOf(output).isBlank()) {
            return String.valueOf(output).trim();
        }
        Object response = envelope.get("response");
        if (response != null && !String.valueOf(response).isBlank()) {
            return String.valueOf(response).trim();
        }
        StringBuilder artifacts = new StringBuilder();
        appendArtifactText(artifacts, envelope);
        String text = artifacts.toString().trim();
        return text.isBlank() ? null : text;
    }

    private static String resolveTaskId(
            List<Map<String, Object>> events,
            Map<String, Object> latestEnvelope,
            Map<String, Object> inputRequiredStatus) {
        String fromEnvelope = stringOrNull(latestEnvelope != null ? latestEnvelope.get("task_id") : null);
        if (fromEnvelope != null) {
            return fromEnvelope;
        }
        if (inputRequiredStatus != null) {
            String fromStatus = stringOrNull(inputRequiredStatus.get("task_id"));
            if (fromStatus != null) {
                return fromStatus;
            }
        }
        for (Map<String, Object> event : events) {
            Optional<String> fromEvent = A2aClientTaskSupport.extractTaskId(event);
            if (fromEvent.isPresent()) {
                return fromEvent.get();
            }
        }
        return null;
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            return null;
        }
        String text = String.valueOf(value);
        return text.isBlank() ? null : text;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> extractStatusFromUpdate(Object statusUpdate) {
        if (!(statusUpdate instanceof Map<?, ?> statusUpdateMap)) {
            return null;
        }
        Object status = ((Map<String, Object>) statusUpdateMap).get("status");
        return status instanceof Map<?, ?> statusMap ? (Map<String, Object>) statusMap : null;
    }

    private static boolean isInputRequiredStatus(Map<String, Object> status) {
        Object state = status.get("state");
        return state != null && String.valueOf(state).toLowerCase().contains("input");
    }

    private static boolean isCompletedStatus(Map<String, Object> status) {
        Object state = status.get("state");
        if (state == null) {
            return false;
        }
        if (state instanceof Map<?, ?> stateMap) {
            Map<String, Object> normalizedState = A2aMapUtils.stringifyKeys(stateMap);
            Object name = normalizedState.get("name");
            if (name == null) {
                name = normalizedState.get("value");
            }
            if (name != null) {
                state = name;
            }
        }
        String normalized = String.valueOf(state).toLowerCase().replace('_', '-');
        return normalized.contains("completed") || "complete".equals(normalized);
    }

    @SuppressWarnings("unchecked")
    private static String extractStatusMessageText(Map<String, Object> status) {
        Object message = status.get("message");
        if (message instanceof String text) {
            return text.isBlank() ? null : text.trim();
        }
        if (!(message instanceof Map<?, ?> messageMap)) {
            return null;
        }
        Map<String, Object> normalized = A2aMapUtils.stringifyKeys(messageMap);
        String fromParts = A2aMapUtils.extractTextFromParts(normalized.get("parts"));
        if (fromParts != null && !fromParts.isBlank()) {
            return fromParts;
        }
        return A2aMapUtils.firstNonBlank(
                A2aMapUtils.stringOrNull(normalized.get("text")),
                A2aMapUtils.stringOrNull(normalized.get("content")));
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> extractTaskStatus(Object rawTask) {
        if (!(rawTask instanceof Map<?, ?> taskMap)) {
            return null;
        }
        Object status = ((Map<String, Object>) taskMap).get("status");
        return status instanceof Map<?, ?> statusMap ? (Map<String, Object>) statusMap : null;
    }

    /**
     * For {@code input_required}, prefer the suspend prompt from status when present; otherwise
     * keep streamed artifact bodies (e.g. POI lists). Working-only delegation_progress artifacts
     * must not mask the real question.
     */
    static String preferInputRequiredOutput(String statusPrompt, String artifactText) {
        if (statusPrompt != null && !statusPrompt.isBlank()) {
            return preferLongerText(statusPrompt, artifactText);
        }
        return artifactText;
    }

    @SuppressWarnings("unchecked")
    private static boolean isWorkingDelegationArtifactUpdate(Map<String, Object> event) {
        Object update = event.get("artifact_update");
        if (!(update instanceof Map<?, ?> updateMap)) {
            return false;
        }
        Object artifact = ((Map<String, Object>) updateMap).get("artifact");
        if (!(artifact instanceof Map<?, ?> artifactMap)) {
            return false;
        }
        Object metadata = ((Map<String, Object>) artifactMap).get("metadata");
        if (!(metadata instanceof Map<?, ?> metadataMap)) {
            return false;
        }
        Map<String, Object> meta = A2aMapUtils.stringifyKeys(metadataMap);
        Object stage = meta.get("stage");
        return DeferredA2aHandoffSettle.isDelegationProgressType(meta.get("result_type"))
                && stage != null
                && RemoteDelegationProgressPayload.STAGE_WORKING.equalsIgnoreCase(String.valueOf(stage));
    }

    private static String resolveInputRequiredPrompt(List<Map<String, Object>> events) {
        String best = null;
        for (Map<String, Object> event : events) {
            if (event.containsKey("status_update")) {
                Map<String, Object> status = extractStatusFromUpdate(event.get("status_update"));
                if (status != null && isInputRequiredStatus(status)) {
                    best = preferLongerText(best, extractStatusMessageText(status));
                }
                if (best == null || best.isBlank()) {
                    Map<String, Object> transformed = A2ATransformer.fromA2aResponse(event);
                    best = preferLongerText(best, extractEnvelopeText(transformed));
                }
            }
            if (event.containsKey("task")) {
                Map<String, Object> status = extractTaskStatus(event.get("task"));
                if (status != null && isInputRequiredStatus(status)) {
                    best = preferLongerText(best, extractStatusMessageText(status));
                }
            }
        }
        return best;
    }

    private static Map<String, Object> preferRicherStatus(
            Map<String, Object> current, Map<String, Object> candidate) {
        if (current == null) {
            return candidate;
        }
        String currentText = extractStatusMessageText(current);
        String candidateText = extractStatusMessageText(candidate);
        if (candidateText != null && !candidateText.isBlank()
                && (currentText == null || candidateText.length() > currentText.length())) {
            return candidate;
        }
        return current;
    }

    private static String preferLongerText(String current, String candidate) {
        if (candidate == null || candidate.isBlank()) {
            return current;
        }
        if (current == null || current.isBlank()) {
            return candidate;
        }
        return candidate.length() > current.length() ? candidate : current;
    }

    @SuppressWarnings("unchecked")
    private static void appendExtractedText(StringBuilder builder, Map<String, Object> partial) {
        Object output = partial.get("output");
        if (output != null && !String.valueOf(output).isBlank()) {
            appendLine(builder, String.valueOf(output));
            return;
        }
        Object response = partial.get("response");
        if (response != null && !String.valueOf(response).isBlank()) {
            appendLine(builder, String.valueOf(response));
            return;
        }
        appendArtifactText(builder, partial);
    }

    @SuppressWarnings("unchecked")
    private static void appendArtifactText(StringBuilder builder, Map<String, Object> partial) {
        Object artifacts = partial.get("artifacts");
        if (!(artifacts instanceof Collection<?> artifactList)) {
            return;
        }
        for (Object artifact : artifactList) {
            if (!(artifact instanceof Map<?, ?> artifactMap)) {
                continue;
            }
            Object parts = ((Map<String, Object>) artifactMap).get("parts");
            String text = A2aMapUtils.extractTextFromParts(parts);
            if (text != null && !text.isBlank()) {
                builder.append(text);
            }
        }
    }

    private static void appendLine(StringBuilder builder, String text) {
        if (text == null || text.isBlank()) {
            return;
        }
        if (!builder.isEmpty()) {
            builder.append('\n');
        }
        builder.append(text);
    }

    private static Map<String, Object> selectResponseEvent(List<Map<String, Object>> events) {
        if (events.isEmpty()) {
            return null;
        }
        Map<String, Object> messageWithText = null;
        Map<String, Object> taskWithContent = null;
        Map<String, Object> artifactUpdate = null;
        Map<String, Object> latestTask = null;

        for (Map<String, Object> event : events) {
            if (event.containsKey("message") && messageHasText(event.get("message"))) {
                messageWithText = event;
            }
            if (event.containsKey("task")) {
                latestTask = event;
                if (taskHasContent(event.get("task"))) {
                    taskWithContent = event;
                }
            }
            if (event.containsKey("artifact_update")) {
                artifactUpdate = event;
            }
        }

        if (messageWithText != null) {
            return messageWithText;
        }
        if (taskWithContent != null) {
            return taskWithContent;
        }
        if (artifactUpdate != null) {
            return artifactUpdate;
        }
        if (latestTask != null) {
            return latestTask;
        }
        return events.get(events.size() - 1);
    }

    @SuppressWarnings("unchecked")
    private static boolean messageHasText(Object message) {
        if (!(message instanceof Map<?, ?> messageMap)) {
            return false;
        }
        return A2aMapUtils.hasTextParts(((Map<String, Object>) messageMap).get("parts"));
    }

    @SuppressWarnings("unchecked")
    private static boolean taskHasContent(Object task) {
        if (!(task instanceof Map<?, ?> taskMap)) {
            return false;
        }
        Map<String, Object> normalized = A2aMapUtils.stringifyKeys(taskMap);
        Object artifacts = normalized.get("artifacts");
        if (artifacts instanceof Collection<?> collection && !collection.isEmpty()) {
            return true;
        }
        Object status = normalized.get("status");
        if (status instanceof Map<?, ?> statusMap) {
            return messageHasText(((Map<String, Object>) statusMap).get("message"));
        }
        return false;
    }
}
