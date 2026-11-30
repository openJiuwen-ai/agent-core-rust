/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.jni.JniMcpAsyncTaskOps;

import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Public API for deferred A2A handoff settle, MCP↔A2A bridge correlation, and
 * remote/MCP progress stage constants.
 * <p>
 * Inlined the former {@code schema.DeferredA2aHandoffSettle} /
 * {@code schema.AsyncDelegationBridge(Registry)} stores so the JVM schema package only carries
 * the cross-JNI interface types. Behaviour is unchanged: the settle slot map and the
 * MCP↔A2A bridge registry live here, and rust writes back through
 * {@code JniDuplexReActAgent} so JVM demo rails keep reading current data.
 */
public final class DuplexAsyncDelegationHandoff {

    public static final String RESULT_TYPE_DELEGATION_PROGRESS = "delegation_progress";

    static {
        // Push the -D system property into the rust core timeout override
        // (core has no JVM property access; non-JNI embeddings keep the env
        // default). Guarded so a pure-Java classpath never fails to load.
        try {
            nativeSetDeferredHandoffTimeoutSeconds(resolveDeferredHandoffTimeoutSeconds());
        } catch (UnsatisfiedLinkError ignored) {
            // Pure-Java / non-JNI embedding.
        }
    }

    private static native void nativeSetDeferredHandoffTimeoutSeconds(long seconds);

    public static final String ASYNC_TASK_ID_KEY = McpAsyncTaskContracts.ASYNC_TASK_ID_KEY;
    public static final String TASK_LOST_MESSAGE = McpAsyncTaskContracts.TASK_LOST_MESSAGE;

    public static final String STAGE_WORKING = RemoteDelegationProgressPayload.STAGE_WORKING;
    public static final String STAGE_INPUT_REQUIRED = RemoteDelegationProgressPayload.STAGE_INPUT_REQUIRED;
    public static final String STAGE_COMPLETED = RemoteDelegationProgressPayload.STAGE_COMPLETED;
    public static final String STAGE_CANCELLED = RemoteDelegationProgressPayload.STAGE_CANCELLED;
    public static final String STAGE_FAILED = RemoteDelegationProgressPayload.STAGE_FAILED;

    private DuplexAsyncDelegationHandoff() {
    }

    // --- deferred settle (was schema.DeferredA2aHandoffSettle) ---

    private static final String DEFERRED_HANDOFF_TIMEOUT_PROPERTY =
            "openjiuwen.a2a.deferred-handoff-timeout-seconds";

    private static final long DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS = 600L;

    private static final ConcurrentHashMap<String, CompletableFuture<Map<String, Object>>> PENDING =
            new ConcurrentHashMap<>();

    private static final ThreadLocal<String> CURRENT_A2A_TASK_ID = new ThreadLocal<>();

    /**
     * Bound for the duration of an A2A handler invoke / stream on this worker thread.
     * Rust {@code jni_callback_rail} mirrors the rust task-local A2A task id here on every
     * rail dispatch so JVM rails see {@link #currentA2aTaskId()}.
     */
    public static void bindA2aTaskId(String a2aTaskId) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            CURRENT_A2A_TASK_ID.remove();
            return;
        }
        CURRENT_A2A_TASK_ID.set(a2aTaskId);
    }

    public static String currentA2aTaskId() {
        return CURRENT_A2A_TASK_ID.get();
    }

    public static void registerDeferredSettle(String a2aTaskId) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            return;
        }
        CompletableFuture<Map<String, Object>> created = new CompletableFuture<>();
        CompletableFuture<Map<String, Object>> existing = PENDING.putIfAbsent(a2aTaskId, created);
        if (existing != null) {
            Loggers.AGENT.info(
                    "[DEFERRED-SETTLE] register reuse pending slot taskId={}", a2aTaskId);
        } else {
            Loggers.AGENT.info("[DEFERRED-SETTLE] register new pending slot taskId={}", a2aTaskId);
        }
    }

    public static boolean hasPendingSettle(String a2aTaskId) {
        return a2aTaskId != null && !a2aTaskId.isBlank() && PENDING.containsKey(a2aTaskId);
    }

    public static boolean completeSettle(String a2aTaskId, Map<String, Object> result) {
        if (a2aTaskId == null || a2aTaskId.isBlank()) {
            return false;
        }
        CompletableFuture<Map<String, Object>> future = PENDING.get(a2aTaskId);
        if (future == null) {
            Loggers.AGENT.warning(
                    "No deferred A2A handoff settle pending for taskId={}", a2aTaskId);
            return false;
        }
        Map<String, Object> payload = result != null ? result : Map.of();
        future.complete(payload);
        Loggers.AGENT.info(
                "[DEFERRED-SETTLE] complete slot taskId={} resultType={} outputLen={}",
                a2aTaskId,
                payload.get("result_type"),
                payload.get("output") != null ? String.valueOf(payload.get("output")).length() : 0);
        return true;
    }

    public static boolean isDelegationProgressType(Object resultType) {
        return resultType != null
                && RESULT_TYPE_DELEGATION_PROGRESS.equalsIgnoreCase(String.valueOf(resultType).trim());
    }

    public static long resolveDeferredHandoffTimeoutSeconds() {
        String configured = System.getProperty(DEFERRED_HANDOFF_TIMEOUT_PROPERTY);
        if (configured != null && !configured.isBlank()) {
            try {
                return Long.parseLong(configured.trim());
            } catch (NumberFormatException ignored) {
                // fall through
            }
        }
        return DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS;
    }

    // --- MCP ↔ A2A bridge (was schema.AsyncDelegationBridgeRegistry) ---

    private static final Map<String, Bridge> BY_MCP_TASK_ID = new ConcurrentHashMap<>();
    private static final Map<String, Bridge> BY_DELEGATE_SESSION = new ConcurrentHashMap<>();

    /**
     * Refresh the bridge row's {@code a2aTaskId} after a deferred settle slot is registered
     * for an existing MCP task (or its delegate session).
     */
    public static void refreshBridgeA2aTaskId(
            String mcpTaskId,
            String delegateSessionId,
            String a2aTaskId) {
        Bridge existing = getByMcpTaskId(mcpTaskId);
        if (existing == null) {
            existing = getByDelegateSessionId(delegateSessionId);
        }
        if (existing == null) {
            return;
        }
        register(Bridge.builder()
                .saSessionId(existing.saSessionId)
                .delegateSessionId(existing.delegateSessionId)
                .remoteAgentId(existing.remoteAgentId)
                .a2aTaskId(a2aTaskId)
                .mcpTaskId(mcpTaskId)
                .delegateCallId(existing.delegateCallId)
                .build());
    }

    public static String a2aTaskIdForMcp(String mcpTaskId) {
        Bridge bridge = getByMcpTaskId(mcpTaskId);
        if (bridge == null || bridge.a2aTaskId == null || bridge.a2aTaskId.isBlank()) {
            throw new IllegalStateException("a2aTaskIdForMcp() returned no value");
        }
        return bridge.a2aTaskId;
    }

    public static String liveA2aTaskId(String delegateSessionId, String supersededMcpTaskId) {
        Bridge live = getByDelegateSessionId(delegateSessionId);
        if (live == null || live.a2aTaskId == null || live.a2aTaskId.isBlank()) {
            throw new IllegalStateException("liveA2aTaskId() returned no value");
        }
        if (supersededMcpTaskId != null
                && supersededMcpTaskId.equals(live.mcpTaskId)) {
            throw new IllegalStateException("liveA2aTaskId() returned no value");
        }
        return live.a2aTaskId;
    }

    public static void removeBridge(String mcpTaskId) {
        if (mcpTaskId == null) {
            return;
        }
        Bridge removed = BY_MCP_TASK_ID.remove(mcpTaskId);
        if (removed != null && removed.delegateSessionId != null) {
            BY_DELEGATE_SESSION.remove(removed.delegateSessionId, removed);
        }
    }

    /**
     * Resolve the DA child conversation id for bridge lookups. Prefer the bridge's own
     * {@code delegateSessionId} when the MCP row exists; otherwise synthesize from SA + agent.
     */
    public static String resolveDelegateSessionId(
            String mcpTaskId,
            String saSessionId,
            String sourceAgent) {
        if (mcpTaskId != null) {
            Bridge bridge = getByMcpTaskId(mcpTaskId);
            if (bridge != null
                    && bridge.delegateSessionId != null
                    && !bridge.delegateSessionId.isBlank()) {
                return bridge.delegateSessionId;
            }
        }
        if (saSessionId != null && sourceAgent != null) {
            String delegateSessionId = saSessionId
                    + DuplexDelegationSession.DELEGATE_SESSION_INFIX
                    + sourceAgent;
            Bridge live = getByDelegateSessionId(delegateSessionId);
            if (live != null
                    && live.delegateSessionId != null
                    && !live.delegateSessionId.isBlank()) {
                return live.delegateSessionId;
            }
            return delegateSessionId;
        }
        throw new IllegalStateException("resolveDelegateSessionId() returned no value");
    }

    private static void register(Bridge bridge) {
        if (bridge == null || bridge.mcpTaskId == null || bridge.mcpTaskId.isBlank()) {
            return;
        }
        BY_MCP_TASK_ID.put(bridge.mcpTaskId, bridge);
        if (bridge.delegateSessionId != null && !bridge.delegateSessionId.isBlank()) {
            BY_DELEGATE_SESSION.put(bridge.delegateSessionId, bridge);
        }
    }

    private static Bridge getByMcpTaskId(String mcpTaskId) {
        if (mcpTaskId == null) {
            throw new IllegalStateException("getByMcpTaskId() returned no value");
        }
        return BY_MCP_TASK_ID.get(mcpTaskId);
    }

    private static Bridge getByDelegateSessionId(String delegateSessionId) {
        if (delegateSessionId == null) {
            throw new IllegalStateException("getByDelegateSessionId() returned no value");
        }
        return BY_DELEGATE_SESSION.get(delegateSessionId);
    }

    /**
     * Correlates a ui-agent async MCP task with the originating SA delegation context.
     */
    private static final class Bridge {
        private final String saSessionId;
        private final String delegateSessionId;
        private final String remoteAgentId;
        private final String a2aTaskId;
        private final String mcpTaskId;
        private final String delegateCallId;

        private Bridge(Builder builder) {
            this.saSessionId = builder.saSessionId;
            this.delegateSessionId = builder.delegateSessionId;
            this.remoteAgentId = builder.remoteAgentId;
            this.a2aTaskId = builder.a2aTaskId;
            this.mcpTaskId = builder.mcpTaskId;
            this.delegateCallId = builder.delegateCallId;
        }

        static Builder builder() {
            return new Builder();
        }

        static final class Builder {
            private String saSessionId;
            private String delegateSessionId;
            private String remoteAgentId;
            private String a2aTaskId;
            private String mcpTaskId;
            private String delegateCallId;

            Builder saSessionId(String saSessionId) {
                this.saSessionId = saSessionId;
                return this;
            }

            Builder delegateSessionId(String delegateSessionId) {
                this.delegateSessionId = delegateSessionId;
                return this;
            }

            Builder remoteAgentId(String remoteAgentId) {
                this.remoteAgentId = remoteAgentId;
                return this;
            }

            Builder a2aTaskId(String a2aTaskId) {
                this.a2aTaskId = a2aTaskId;
                return this;
            }

            Builder mcpTaskId(String mcpTaskId) {
                this.mcpTaskId = mcpTaskId;
                return this;
            }

            Builder delegateCallId(String delegateCallId) {
                this.delegateCallId = delegateCallId;
                return this;
            }

            Bridge build() {
                return new Bridge(this);
            }
        }
    }

    // --- MCP progress resolve / settle helpers ---

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /**
     * Resolves the progress payload for a background completion round.
     * Prefers the task-bound payload on {@link DuplexRoundContext}; falls back to the
     * rust holder cache (destructive poll, then non-destructive peek).
     */
    public static McpAsyncTaskProgressPayload resolveProgressPayload(String mcpTaskId) {
        McpAsyncTaskProgressPayload payload = DuplexRoundContext.getMcpAsyncTaskProgressPayload();
        if (payload != null) {
            return payload;
        }
        String json = JniMcpAsyncTaskOps.resolveProgressPayloadJson(mcpTaskId);
        if (json == null || json.isBlank()) {
            throw new IllegalStateException("resolveProgressPayload() returned no value");
        }
        try {
            Map<String, Object> map = MAPPER.readValue(json, new TypeReference<>() {});
            return McpAsyncTaskProgressPayload.fromProgressMap(map);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("resolveProgressPayload() returned no value");
        }
    }

    /**
     * @return {@code true} when a live rust context was found and cancelled
     */
    public static boolean cancelTask(String mcpTaskId) {
        if (mcpTaskId == null || mcpTaskId.isBlank()) {
            return false;
        }
        try {
            boolean cancelled = JniMcpAsyncTaskOps.cancelTask(mcpTaskId);
            Loggers.AGENT.info(
                    "[duplex-runtime] runtime=rust op=DuplexAsyncDelegationHandoff.cancelTask "
                            + "mcpTaskId={} cancelled={}",
                    mcpTaskId, cancelled);
            return cancelled;
        } catch (UnsatisfiedLinkError | ExceptionInInitializerError e) {
            Loggers.AGENT.warning(
                    "[duplex-runtime] DuplexAsyncDelegationHandoff.cancelTask JNI unavailable: {}",
                    e.toString());
            return false;
        }
    }

    /** Cleans up holder state and releases delivery latches after A2A settle. */
    public static void afterProgressSettled(String mcpTaskId, String stage) {
        JniMcpAsyncTaskOps.afterProgressSettled(mcpTaskId, stage);
    }

    // --- test helpers ---

    public static void clearForTests() {
        BY_MCP_TASK_ID.clear();
        BY_DELEGATE_SESSION.clear();
        PENDING.clear();
        CURRENT_A2A_TASK_ID.remove();
    }

    public static void registerBridgeForTests(
            String saSessionId,
            String delegateSessionId,
            String remoteAgentId,
            String a2aTaskId,
            String mcpTaskId) {
        register(Bridge.builder()
                .saSessionId(saSessionId)
                .delegateSessionId(delegateSessionId)
                .remoteAgentId(remoteAgentId)
                .a2aTaskId(a2aTaskId)
                .mcpTaskId(mcpTaskId)
                .build());
    }
}
