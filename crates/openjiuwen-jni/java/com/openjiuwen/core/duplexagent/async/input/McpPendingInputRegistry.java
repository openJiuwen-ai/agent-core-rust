/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.input;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskRpcSteps;
import io.modelcontextprotocol.spec.McpSchema;

import java.time.Instant;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;

/**
 * In-memory registry of MCP tasks waiting for {@code input_resp} from an LLM
 * continuation round. Keyed by {@code correlationId}; consulted by
 * {@link com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail} and {@link McpAsyncTaskRunner}.
 */
public final class McpPendingInputRegistry {

    private static final McpPendingInputRegistry INSTANCE =
            new McpPendingInputRegistry(McpTaskRpcSteps.DEFAULT_TASK_TTL_MS);

    private final long ttlMs;
    private final ConcurrentHashMap<String, PendingMcpInput> byCorrelation = new ConcurrentHashMap<>();

    private McpPendingInputRegistry(long ttlMs) {
        this.ttlMs = ttlMs;
    }

    public static McpPendingInputRegistry getInstance() {
        return INSTANCE;
    }

    /** Visible for unit tests. */
    static McpPendingInputRegistry createForTest(long ttlMs) {
        return new McpPendingInputRegistry(ttlMs);
    }

    public void register(PendingMcpInput pending) {
        if (pending == null || pending.correlationId() == null) {
            return;
        }
        evictExpired();
        byCorrelation.put(pending.correlationId(), pending);
        Loggers.AGENT.debug("[MCP-PENDING] register correlationId={}, taskId={}, sessionId={}",
                pending.correlationId(), pending.mcpTaskId(), pending.sessionId());
    }

    public Optional<PendingMcpInput> findByCorrelation(String correlationId) {
        evictExpired();
        return Optional.ofNullable(byCorrelation.get(correlationId));
    }

    public Optional<PendingMcpInput> findByMcpTaskId(String mcpTaskId) {
        evictExpired();
        return byCorrelation.values().stream()
                .filter(p -> mcpTaskId != null && mcpTaskId.equals(p.mcpTaskId()) && !p.completed())
                .findFirst();
    }

    public boolean hasWaitingForSession(String sessionId) {
        if (sessionId == null) {
            return false;
        }
        evictExpired();
        for (PendingMcpInput pending : byCorrelation.values()) {
            if (sessionId.equals(pending.sessionId()) && !pending.completed()) {
                return true;
            }
        }
        return false;
    }

    public Optional<PendingMcpInput> findOpenBySessionId(String sessionId) {
        if (sessionId == null) {
            return Optional.empty();
        }
        evictExpired();
        return byCorrelation.values().stream()
                .filter(p -> sessionId.equals(p.sessionId()) && !p.completed())
                .findFirst();
    }

    /**
     * Mark a pending entry completed and resolve its future with {@code content}.
     *
     * @return {@code true} when a waiting entry was found and completed
     */
    public boolean complete(String correlationId, Map<String, Object> content) {
        PendingMcpInput pending = byCorrelation.get(correlationId);
        if (pending == null || pending.completed()) {
            return false;
        }
        Map<String, Object> safeContent = content != null ? content : Map.of();
        pending.markCompleted(safeContent);
        pending.responseFuture().complete(safeContent);
        Loggers.AGENT.info("[MCP-PENDING] complete correlationId={}, taskId={}, keys={}",
                correlationId, pending.mcpTaskId(), safeContent.keySet());
        return true;
    }

    public Optional<Map<String, Object>> getCompletedContent(String correlationId) {
        PendingMcpInput pending = byCorrelation.get(correlationId);
        if (pending == null || !pending.completed()) {
            return Optional.empty();
        }
        return Optional.ofNullable(pending.completedContent());
    }

    public void remove(String correlationId) {
        if (correlationId != null) {
            byCorrelation.remove(correlationId);
        }
    }

    /**
     * Unblock any pending {@code input_resp} wait for {@code mcpTaskId} when the
     * server has moved the task to a terminal state (e.g. {@code cancelled}).
     */
    public void releaseByMcpTaskId(String mcpTaskId) {
        if (mcpTaskId == null) {
            return;
        }
        evictExpired();
        for (PendingMcpInput pending : byCorrelation.values()) {
            if (mcpTaskId.equals(pending.mcpTaskId()) && !pending.completed()) {
                pending.markCompleted(Map.of());
                if (!pending.responseFuture().isDone()) {
                    pending.responseFuture().complete(Map.of());
                }
                Loggers.AGENT.info("[MCP-PENDING] releaseByMcpTaskId taskId={} correlationId={}",
                        mcpTaskId, pending.correlationId());
            }
        }
    }

    /** Clears all entries — test only. */
    void clearForTests() {
        byCorrelation.clear();
    }

    private void evictExpired() {
        if (ttlMs <= 0) {
            return;
        }
        Instant cutoff = Instant.now().minusMillis(ttlMs);
        byCorrelation.entrySet().removeIf(entry -> entry.getValue().createdAt().isBefore(cutoff));
    }

    public static final class PendingMcpInput {
        private final String correlationId;
        private final String mcpTaskId;
        private final String sessionId;
        private final String inputRequestKey;
        private final McpSchema.ElicitRequest elicit;
        private final CompletableFuture<Map<String, Object>> responseFuture;
        private final Instant createdAt;
        private volatile boolean completed;
        private volatile Map<String, Object> completedContent;

        public PendingMcpInput(
                String correlationId,
                String mcpTaskId,
                String sessionId,
                String inputRequestKey,
                McpSchema.ElicitRequest elicit,
                CompletableFuture<Map<String, Object>> responseFuture) {
            this.correlationId = correlationId;
            this.mcpTaskId = mcpTaskId;
            this.sessionId = sessionId;
            this.inputRequestKey = inputRequestKey;
            this.elicit = elicit;
            this.responseFuture = responseFuture != null ? responseFuture : new CompletableFuture<>();
            this.createdAt = Instant.now();
        }

        public String correlationId() { return correlationId; }

        public String mcpTaskId() { return mcpTaskId; }

        public String sessionId() { return sessionId; }

        public String inputRequestKey() { return inputRequestKey; }

        public McpSchema.ElicitRequest elicit() { return elicit; }

        public CompletableFuture<Map<String, Object>> responseFuture() { return responseFuture; }

        public Instant createdAt() { return createdAt; }

        public boolean completed() { return completed; }

        public Map<String, Object> completedContent() { return completedContent; }

        void markCompleted(Map<String, Object> content) {
            this.completed = true;
            this.completedContent = content;
        }
    }
}
