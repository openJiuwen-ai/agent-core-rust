/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Stamps {@link BaseMessage#getMetadata()} with task-scoped tags before context buffer writes.
 * <p>
 * Used by same-session parallel query isolation: committed buffer pairs carry {@link #TASK_REF_KEY};
 * in-flight model-call scratch (deferred U, staging T) is marked {@link #MODEL_CALL_EPHEMERAL_KEY}
 * and filtered by {@code TaskScopedModelFilterRail}.
 */
public final class MessageStamper {

    public static final String TASK_REF_KEY = MessageMetadataKeys.TASK_REF_KEY;
    public static final String UATA_TAG_KEY = MessageMetadataKeys.UATA_TAG_KEY;
    public static final String UA_TURN_SEQ_KEY = MessageMetadataKeys.UA_TURN_SEQ_KEY;

    /** Model-call-only message not yet atomically committed to the shared session buffer. */
    public static final String MODEL_CALL_EPHEMERAL_KEY = MessageMetadataKeys.MODEL_CALL_EPHEMERAL_KEY;

    /** Message metadata for synthetic background delegation completion turns. */
    public static final String METADATA_BACKGROUND_COMPLETION = MessageMetadataKeys.METADATA_BACKGROUND_COMPLETION;

    /**
     * Cross-card log correlation key (emitted as {@code event_id=} by ModelCallLoggingRail).
     * Keep in sync with demo {@code ModelCallLoggingRail.META_EVENT_ID}.
     */
    public static final String METADATA_EVENT_ID = MessageMetadataKeys.METADATA_EVENT_ID;

    private static final java.util.regex.Pattern PROGRESS_STAGE =
            java.util.regex.Pattern.compile("stage=([a-z_]+)", java.util.regex.Pattern.CASE_INSENSITIVE);
    private static final java.util.regex.Pattern PROGRESS_MCP_TASK =
            java.util.regex.Pattern.compile("mcp_task_id=([^，,\\s。]+)", java.util.regex.Pattern.CASE_INSENSITIVE);
    private static final java.util.regex.Pattern PROGRESS_AGENT =
            java.util.regex.Pattern.compile("远程委派进度通知：([^，,\\s]+)");

    private MessageStamper() {
    }

    /**
     * Stamp {@link #METADATA_EVENT_ID} when absent. Used for progress U/A that may appear on
     * both speak and main LLM cards.
     */
    public static void ensureEventId(BaseMessage message, String eventId) {
        if (message == null || eventId == null || eventId.isBlank()) {
            return;
        }
        Map<String, Object> metadata = copyMetadataMap(message.getMetadata());
        if (metadata == null) {
            metadata = new LinkedHashMap<>();
        }
        Object existing = metadata.get(METADATA_EVENT_ID);
        if (existing != null && !String.valueOf(existing).isBlank()) {
            return;
        }
        metadata.put(METADATA_EVENT_ID, eventId);
        message.setMetadata(metadata);
    }

    /**
     * Build {@code progress:{agent}:{stage}:{mcpTaskId}} from a synthetic progress user query,
     * or null when the query is not a progress notification.
     */
    public static String progressEventBase(String query) {
        if (query == null || query.isBlank()) {
            return null;
        }
        if (!query.contains("stage=") || !query.contains("mcp_task_id=")) {
            return null;
        }
        java.util.regex.Matcher stageMatcher = PROGRESS_STAGE.matcher(query);
        java.util.regex.Matcher mcpMatcher = PROGRESS_MCP_TASK.matcher(query);
        if (!stageMatcher.find() || !mcpMatcher.find()) {
            return null;
        }
        String stage = stageMatcher.group(1);
        String mcp = mcpMatcher.group(1);
        if (stage == null || stage.isBlank() || mcp == null || mcp.isBlank()) {
            return null;
        }
        String agent = "remote";
        java.util.regex.Matcher agentMatcher = PROGRESS_AGENT.matcher(query);
        if (agentMatcher.find() && agentMatcher.group(1) != null && !agentMatcher.group(1).isBlank()) {
            agent = agentMatcher.group(1).trim();
        }
        return "progress:" + agent + ":" + stage + ":" + mcp;
    }

    /** Stamp progress {@code event_id} on U ({@code :U}) / A ({@code :A}) when query matches. */
    public static void stampProgressEventIds(String query, BaseMessage user, BaseMessage assistant) {
        String base = progressEventBase(query);
        if (base == null) {
            return;
        }
        ensureEventId(user, base + ":U");
        ensureEventId(assistant, base + ":A");
    }

    public static UserMessage stampUser(String query, String taskId, int uaTurnSeq) {
        UserMessage user = new UserMessage(query != null ? query : "");
        applyUaPairMetadata(user, taskId, uaTurnSeq);
        return user;
    }

    /** Marks a message as model-call scratch (excluded from other parallel react tasks). */
    public static <T extends BaseMessage> T markModelCallEphemeral(T message) {
        if (message == null) {
            return null;
        }
        Map<String, Object> metadata = copyMetadataMap(message.getMetadata());
        if (metadata == null) {
            metadata = new LinkedHashMap<>();
        }
        metadata.put(MODEL_CALL_EPHEMERAL_KEY, true);
        message.setMetadata(metadata);
        return message;
    }

    public static List<BaseMessage> markModelCallEphemeral(List<BaseMessage> messages) {
        if (messages == null || messages.isEmpty()) {
            return List.of();
        }
        List<BaseMessage> marked = new ArrayList<>(messages.size());
        for (BaseMessage message : messages) {
            if (message instanceof SystemMessage) {
                marked.add(message);
                continue;
            }
            marked.add(markModelCallEphemeral(copyMessage(message)));
        }
        return marked;
    }

    /** Synthetic user turn for background delegation completion (no {@link #UA_TURN_SEQ_KEY}). */
    public static UserMessage stampBackgroundCompletionUser(String query, String taskId) {
        UserMessage user = new UserMessage(query != null ? query : "");
        Map<String, Object> metadata = copyMetadataMap(user.getMetadata());
        if (metadata == null) {
            metadata = new LinkedHashMap<>();
        }
        if (taskId != null && !taskId.isBlank()) {
            metadata.put(TASK_REF_KEY, taskId);
        }
        metadata.put(METADATA_BACKGROUND_COMPLETION, true);
        user.setMetadata(metadata);
        String progressBase = progressEventBase(query);
        if (progressBase != null) {
            ensureEventId(user, progressBase + ":U");
        }
        return user;
    }

    public static AssistantMessage stampBackgroundCompletionAssistant(
            AssistantMessage assistant,
            String taskId) {
        AssistantMessage stamped = stampAssistant(assistant, taskId, -1);
        Map<String, Object> metadata = copyMetadataMap(stamped.getMetadata());
        if (metadata == null) {
            metadata = new LinkedHashMap<>();
        }
        metadata.put(METADATA_BACKGROUND_COMPLETION, true);
        stamped.setMetadata(metadata);
        return stamped;
    }

    /** Stamp {@link #TASK_REF_KEY} and {@link #METADATA_BACKGROUND_COMPLETION} on non-system messages. */
    public static List<BaseMessage> stampBackgroundCompletion(
            List<BaseMessage> messages,
            String taskId,
            int round) {
        List<BaseMessage> stamped = stamp(messages, taskId, round);
        for (BaseMessage message : stamped) {
            if (message instanceof SystemMessage) {
                continue;
            }
            Map<String, Object> metadata = copyMetadataMap(message.getMetadata());
            if (metadata == null) {
                metadata = new LinkedHashMap<>();
            }
            metadata.put(METADATA_BACKGROUND_COMPLETION, true);
            message.setMetadata(metadata);
        }
        return stamped;
    }

    public static AssistantMessage stampAssistant(AssistantMessage assistant, String taskId, int uaTurnSeq) {
        if (assistant == null) {
            return AssistantMessage.builder().content("").build();
        }
        AssistantMessage stamped = AssistantMessage.builder()
                .role(assistant.getRole())
                .content(assistant.getContent())
                .name(assistant.getName())
                .metadata(copyMetadataMap(assistant.getMetadata()))
                .toolCalls(copyToolCalls(assistant.getToolCalls()))
                .usageMetadata(assistant.getUsageMetadata())
                .finishReason(assistant.getFinishReason())
                .parserContent(assistant.getParserContent())
                .reasoningContent(assistant.getReasoningContent())
                .build();
        applyUaPairMetadata(stamped, taskId, uaTurnSeq);
        return stamped;
    }

    private static void applyUaPairMetadata(BaseMessage message, String taskId, int uaTurnSeq) {
        Map<String, Object> metadata = copyMetadataMap(message.getMetadata());
        if (metadata == null) {
            metadata = new LinkedHashMap<>();
        }
        if (taskId != null && !taskId.isBlank()) {
            metadata.put(TASK_REF_KEY, taskId);
        }
        if (uaTurnSeq >= 0) {
            metadata.put(UA_TURN_SEQ_KEY, uaTurnSeq);
        }
        message.setMetadata(metadata.isEmpty() ? null : metadata);
    }

    /**
     * Stamp {@link #TASK_REF_KEY} on non-system messages. Does not write {@link #UATA_TAG_KEY}.
     */
    public static List<BaseMessage> stamp(List<BaseMessage> messages, String taskId) {
        return stamp(messages, taskId, -1);
    }

    /**
     * Stamp task metadata on non-system messages.
     *
     * @param messages input messages (not mutated)
     * @param taskId   current task id; when blank, returns the same message references in a new list
     * @param round    when {@code >= 0}, also writes {@link #UATA_TAG_KEY} as {@code taskId + "_" + round}
     * @return stamped copies (system messages are returned unchanged)
     */
    public static List<BaseMessage> stamp(List<BaseMessage> messages, String taskId, int round) {
        if (messages == null || messages.isEmpty()) {
            return List.of();
        }
        if (taskId == null || taskId.isBlank()) {
            return List.copyOf(messages);
        }

        List<BaseMessage> stamped = new ArrayList<>(messages.size());
        for (BaseMessage message : messages) {
            if (message instanceof SystemMessage) {
                stamped.add(message);
                continue;
            }
            BaseMessage copy = copyMessage(message);
            applyTaskMetadata(copy, taskId, round);
            stamped.add(copy);
        }
        return stamped;
    }

    private static void applyTaskMetadata(BaseMessage copy, String taskId, int round) {
        Map<String, Object> metadata = copyMetadataMap(copy.getMetadata());
        if (metadata == null) {
            metadata = new LinkedHashMap<>();
        }
        metadata.put(TASK_REF_KEY, taskId);
        if (round >= 0) {
            metadata.put(UATA_TAG_KEY, taskId + "_" + round);
        }
        copy.setMetadata(metadata);
    }

    private static Map<String, Object> copyMetadataMap(Map<String, Object> metadata) {
        if (metadata == null || metadata.isEmpty()) {
            return null;
        }
        return new LinkedHashMap<>(metadata);
    }

    private static BaseMessage copyMessage(BaseMessage message) {
        if (message instanceof AssistantMessage assistantMessage) {
            return AssistantMessage.builder()
                    .role(assistantMessage.getRole())
                    .content(assistantMessage.getContent())
                    .name(assistantMessage.getName())
                    .metadata(copyMetadataMap(assistantMessage.getMetadata()))
                    .toolCalls(copyToolCalls(assistantMessage.getToolCalls()))
                    .usageMetadata(assistantMessage.getUsageMetadata())
                    .finishReason(assistantMessage.getFinishReason())
                    .parserContent(assistantMessage.getParserContent())
                    .reasoningContent(assistantMessage.getReasoningContent())
                    .build();
        }
        if (message instanceof ToolMessage toolMessage) {
            ToolMessage copy = new ToolMessage();
            copy.setRole(toolMessage.getRole());
            copy.setContent(toolMessage.getContent());
            copy.setName(toolMessage.getName());
            copy.setToolCallId(toolMessage.getToolCallId());
            copy.setMetadata(copyMetadataMap(toolMessage.getMetadata()));
            return copy;
        }
        if (message instanceof UserMessage userMessage) {
            UserMessage copy = new UserMessage();
            copy.setRole(userMessage.getRole());
            copy.setContent(userMessage.getContent());
            copy.setName(userMessage.getName());
            copy.setMetadata(copyMetadataMap(userMessage.getMetadata()));
            return copy;
        }
        BaseMessage copy = new BaseMessage();
        copy.setRole(message.getRole());
        copy.setContent(message.getContent());
        copy.setName(message.getName());
        copy.setMetadata(copyMetadataMap(message.getMetadata()));
        return copy;
    }

    private static List<ToolCall> copyToolCalls(List<ToolCall> source) {
        if (source == null) {
            return null;
        }
        List<ToolCall> copies = new ArrayList<>(source.size());
        for (ToolCall toolCall : source) {
            if (toolCall == null) {
                continue;
            }
            copies.add(ToolCall.builder()
                    .id(toolCall.getId())
                    .type(toolCall.getType())
                    .name(toolCall.getName())
                    .arguments(toolCall.getArguments())
                    .index(toolCall.getIndex())
                    .build());
        }
        return copies;
    }
}
