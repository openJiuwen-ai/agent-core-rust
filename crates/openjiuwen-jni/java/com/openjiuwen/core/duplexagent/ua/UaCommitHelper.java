/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.ua;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.context.SessionLockedModelContext;
import com.openjiuwen.core.context.StatefulContext;
import com.openjiuwen.core.context.context.SessionModelContext;
import com.openjiuwen.core.duplexagent.schema.MessageStamper;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.session.Session;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;

/**
 * Commits message pairs atomically to the shared session buffer: User+Assistant (UA) or Tool(s)+Assistant (TA).
 * <p>Thin-shell: rust ReactLoop owns live UA/TA commits; this helper remains for
 * java-legacy matcher / in-flight / A2A progress speak paths.
 */
public final class UaCommitHelper {

    private static final int LOG_PREVIEW_MAX = 160;
    private static final Pattern PROGRESS_STAGE =
            Pattern.compile("stage=([a-z_]+)", Pattern.CASE_INSENSITIVE);

    /**
     * When true, each CHECKPOINT-COMMIT also merges the context into {@code session.state("context")}
     * so parallel same-session paths that call {@code createContext}/{@code loadStateFromSession}
     * see the latest UA/TA (including barge mock T/A).
     */
    private static volatile boolean checkpointPersistEnabled;

    private UaCommitHelper() {
    }

    public static void setCheckpointPersistEnabled(boolean enabled) {
        checkpointPersistEnabled = enabled;
    }

    public static boolean isCheckpointPersistEnabled() {
        return checkpointPersistEnabled;
    }

    public static void commitUaPair(
            ModelContext context,
            String query,
            AssistantMessage assistant,
            String taskId,
            int uaTurnSeq,
            String sessionId,
            UaCommitListener listener) {
        if (context == null || query == null || assistant == null) {
            return;
        }
        UserMessage user = MessageStamper.stampUser(query, taskId, uaTurnSeq);
        AssistantMessage stampedAssistant = MessageStamper.stampAssistant(assistant, taskId, uaTurnSeq);
        List<BaseMessage> pair = List.of(user, stampedAssistant);
        int checkpointSize = addMessagesPair(context, pair);
        logCheckpointCommit(
                "UA",
                sessionId,
                taskId,
                uaTurnSeq,
                null,
                query,
                assistant.getContentAsString(),
                List.of(),
                checkpointSize);
        maybePersistCheckpoint(context);
        if (listener != null) {
            listener.onUaPairCommitted(sessionId, uaTurnSeq);
        }
    }

    /**
     * Commits synthetic User+Assistant for a background delegation completion round.
     * Does not notify {@link UaCommitListener} (not a real user turn).
     */
    public static void commitBackgroundCompletionUaPair(
            ModelContext context,
            String query,
            AssistantMessage assistant,
            String taskId,
            String sessionId) {
        if (context == null || query == null || assistant == null) {
            return;
        }
        UserMessage user = MessageStamper.stampBackgroundCompletionUser(query, taskId);
        AssistantMessage stampedAssistant = MessageStamper.stampBackgroundCompletionAssistant(assistant, taskId);
        MessageStamper.stampProgressEventIds(query, user, stampedAssistant);
        List<BaseMessage> pair = List.of(user, stampedAssistant);
        int checkpointSize = addMessagesPair(context, pair);
        logCheckpointCommit(
                "N",
                sessionId,
                taskId,
                null,
                extractProgressStage(query),
                query,
                assistant.getContentAsString(),
                List.of(),
                checkpointSize);
        maybePersistCheckpoint(context);
    }

    /**
     * Commits Tool(s)+Assistant for a background delegation completion round.
     */
    public static void commitBackgroundCompletionTaPair(
            ModelContext context,
            List<ToolMessage> toolMessages,
            AssistantMessage assistant,
            String taskId,
            int round) {
        if (context == null || toolMessages == null || toolMessages.isEmpty() || assistant == null) {
            return;
        }
        List<BaseMessage> pair = new ArrayList<>(toolMessages.size() + 1);
        pair.addAll(MessageStamper.stampBackgroundCompletion(new ArrayList<>(toolMessages), taskId, round));
        pair.add(MessageStamper.stampBackgroundCompletionAssistant(assistant, taskId));
        int checkpointSize = addMessagesPair(context, pair);
        logCheckpointCommit(
                "TA_BG",
                context.sessionId(),
                taskId,
                round,
                extractProgressStage(firstToolContent(toolMessages)),
                firstToolContent(toolMessages),
                assistant.getContentAsString(),
                toolCallIds(toolMessages),
                checkpointSize);
        maybePersistCheckpoint(context);
    }

    public static void commitUaPair(
            ModelContext context,
            String query,
            String answerText,
            String taskId,
            int uaTurnSeq,
            String sessionId,
            UaCommitListener listener) {
        commitUaPair(
                context,
                query,
                new AssistantMessage(answerText != null ? answerText : ""),
                taskId,
                uaTurnSeq,
                sessionId,
                listener);
    }

    /**
     * Commits Tool message(s) and the following Assistant reply atomically (TA pair).
     * Does not write {@link MessageStamper#UA_TURN_SEQ_KEY}; only {@link MessageStamper#TASK_REF_KEY} (and round tag on tools).
     */
    public static void commitTaPair(
            ModelContext context,
            List<ToolMessage> toolMessages,
            AssistantMessage assistant,
            String taskId,
            int round) {
        if (context == null || toolMessages == null || toolMessages.isEmpty() || assistant == null) {
            return;
        }
        List<BaseMessage> pair = new ArrayList<>(toolMessages.size() + 1);
        pair.addAll(MessageStamper.stamp(new ArrayList<>(toolMessages), taskId, round));
        pair.add(MessageStamper.stampAssistant(assistant, taskId, -1));
        int checkpointSize = addMessagesPair(context, pair);
        logCheckpointCommit(
                "TA",
                context.sessionId(),
                taskId,
                round,
                null,
                firstToolContent(toolMessages),
                assistant.getContentAsString(),
                toolCallIds(toolMessages),
                checkpointSize);
        maybePersistCheckpoint(context);
    }

    private static int addMessagesPair(ModelContext context, List<BaseMessage> pair) {
        List<BaseMessage> updated = context.addMessages(pair);
        return updated != null ? updated.size() : -1;
    }

    /**
     * Flush the committed buffer into session checkpoint so concurrent
     * {@code createContext} reloads cannot wipe unsaved UA/TA.
     */
    static void maybePersistCheckpoint(ModelContext context) {
        if (!checkpointPersistEnabled || context == null) {
            return;
        }
        try {
            ModelContext unwrapped = SessionLockedModelContext.unwrapFully(context);
            if (!(unwrapped instanceof SessionModelContext sessionContext)) {
                return;
            }
            Session session = sessionContext.sessionRef();
            if (session == null || !(unwrapped instanceof StatefulContext stateful)) {
                return;
            }
            Map<String, Object> all = new HashMap<>();
            Object raw = session.getState("context");
            if (raw instanceof Map<?, ?> existing) {
                for (Map.Entry<?, ?> entry : existing.entrySet()) {
                    if (entry.getKey() != null && entry.getValue() != null) {
                        all.put(String.valueOf(entry.getKey()), entry.getValue());
                    }
                }
            }
            all.put(sessionContext.contextId(), stateful.saveState());
            session.updateState(Map.of("context", all));
        } catch (RuntimeException e) {
            Loggers.AGENT.warn(
                    "CHECKPOINT persist failed sessionId={}: {}",
                    context.sessionId(),
                    e.getMessage());
        }
    }

    private static void logCheckpointCommit(
            String kind,
            String sessionId,
            String taskId,
            Integer seqOrRound,
            String stage,
            String userOrToolPreview,
            String assistantPreview,
            List<String> toolCallIds,
            int checkpointSize) {
        Loggers.AGENT.info(
                "[CHECKPOINT-COMMIT] kind={}, sessionId={}, taskId={}, seq={}, stage={}, "
                        + "toolCallIds={}, checkpointSize={}, U/N_preview={}, A_preview={}",
                kind,
                sessionId != null ? sessionId : "-",
                taskId != null ? taskId : "-",
                seqOrRound != null ? seqOrRound : "-",
                stage != null ? stage : "-",
                toolCallIds == null || toolCallIds.isEmpty() ? "-" : String.join(",", toolCallIds),
                checkpointSize,
                preview(userOrToolPreview),
                preview(assistantPreview));
    }

    private static List<String> toolCallIds(List<ToolMessage> toolMessages) {
        if (toolMessages == null || toolMessages.isEmpty()) {
            return List.of();
        }
        return toolMessages.stream()
                .map(ToolMessage::getToolCallId)
                .filter(id -> id != null && !id.isBlank())
                .collect(Collectors.toList());
    }

    private static String firstToolContent(List<ToolMessage> toolMessages) {
        if (toolMessages == null || toolMessages.isEmpty()) {
            return null;
        }
        Object content = toolMessages.get(0).getContent();
        return content != null ? String.valueOf(content) : null;
    }

    private static String extractProgressStage(String text) {
        if (text == null || text.isBlank()) {
            return null;
        }
        Matcher matcher = PROGRESS_STAGE.matcher(text);
        return matcher.find() ? matcher.group(1) : null;
    }

    private static String preview(String text) {
        if (text == null) {
            return "";
        }
        String normalized = text.replace('\n', ' ').trim();
        return normalized.length() <= LOG_PREVIEW_MAX
                ? normalized
                : normalized.substring(0, LOG_PREVIEW_MAX) + "...";
    }
}
