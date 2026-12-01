/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteView;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.jni.JniAgentSessionApi;

import java.util.List;
import java.util.Map;
import java.util.LinkedHashMap;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Session-scoped visibility for pending remote delegation + sticky child
 * conversation id.
 * <p>
 * Pure JVM thunk over the rust core: {@link #pending} reads the authoritative
 * rust session state via {@link JniAgentSessionApi#nativeGetStateBySessionId},
 * so the JVM never keeps a second delegation ledger. Application code should
 * use this (and {@link PendingRemoteView}) instead of the persistence DTOs.
 */
public final class DuplexDelegationSession {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** Map key for sticky remote base URL on A2A / tool results. */
    public static final String REMOTE_BASE_URL = "remote_base_url";

    /** Session state key holding the pending remote row (rust-authoritative). */
    static final String PENDING_STATE_KEY = "openjiuwen.pending_remote_delegation";

    /** Infix joining SA session id and remote agent id into a delegate session id. */
    public static final String DELEGATE_SESSION_INFIX = ":delegate:";

    // -----------------------------------------------------------------
    // Write / query thin shells — rust core owns the stores; these delegate
    // to the rust DuplexDelegationSession via JniAgentSessionApi natives.
    // -----------------------------------------------------------------


    /** 待处理委派的一次快照。 */
    public record PendingDelegation(String remoteAgentId, String childConversationId, String a2aTaskId,
            String mcpTaskId, String pendingPrompt, String remoteBaseUrl, boolean asyncMcpInFlight) {
    }

    /** 被停住的工具调用。 */
    public record GatedToolParked(String callId, String toolName, String argumentsJson,
            String hostTaskId, String originalUserQuery) {
    }

    /** 仅测试用的 live-open 注册参数。 */
    public record LiveOpenRegistration(String callId, String toolName, String userQuery,
            String hostTaskId, int uaTurnSeq) {
    }

    public static void upsertPending(Session session, PendingDelegation pending) {
        String remoteAgentId = pending.remoteAgentId();
        String childConversationId = pending.childConversationId();
        String a2aTaskId = pending.a2aTaskId();
        String mcpTaskId = pending.mcpTaskId();
        String pendingPrompt = pending.pendingPrompt();
        String remoteBaseUrl = pending.remoteBaseUrl();
        boolean asyncMcpInFlight = pending.asyncMcpInFlight();
        if (session == null || session.getSessionId() == null) {
            return;
        }
        JniAgentSessionApi.nativeUpsertPending(new Object[] {
                session.getSessionId(),
                remoteAgentId,
                childConversationId,
                a2aTaskId,
                mcpTaskId,
                pendingPrompt,
                remoteBaseUrl,
                asyncMcpInFlight});
    }

    public static void clearPending(Session session) {
        if (session == null || session.getSessionId() == null) {
            return;
        }
        JniAgentSessionApi.nativeClearPending(session.getSessionId());
    }

    public static boolean hasPending(Session session, String agentId) {
        if (session == null || session.getSessionId() == null || agentId == null) {
            return false;
        }
        // pending() 在无挂起项时抛 IllegalStateException（原实现返回 null）；
        // hasPending 的契约是只返回布尔，因此这里把「无挂起」映射为 false。
        try {
            return agentId.equalsIgnoreCase(pending(session).remoteAgentId());
        } catch (IllegalStateException noPending) {
            return false;
        }
    }

    public static void parkGatedTool(Session session, GatedToolParked parked) {
        String callId = parked.callId();
        String toolName = parked.toolName();
        String argumentsJson = parked.argumentsJson();
        String hostTaskId = parked.hostTaskId();
        String originalUserQuery = parked.originalUserQuery();
        if (session == null || session.getSessionId() == null) {
            return;
        }
        JniAgentSessionApi.nativeParkGatedTool(new Object[] {
                session.getSessionId(), callId, toolName, argumentsJson, hostTaskId, originalUserQuery});
    }

    /** Host task id stamped on the assistant message, or null. */
    public static String hostTaskRefFromMetadata(Map<String, Object> assistantMetadata) {
        if (assistantMetadata == null) {
            throw new IllegalStateException("hostTaskRefFromMetadata() returned no value");
        }
        Object ref = assistantMetadata.get("task_ref");
        if (ref == null || String.valueOf(ref).isBlank()) {
            throw new IllegalStateException("hostTaskRefFromMetadata() returned no value");
        }
        return String.valueOf(ref);
    }

    public static boolean hasLiveOpen(Session session, String agentId) {
        if (session == null || session.getSessionId() == null || agentId == null) {
            return false;
        }
        return JniAgentSessionApi.nativeHasLiveOpen(session.getSessionId(), agentId);
    }

    /**
     * Other live {@code *-agent} tool names still open on the session (excludes
     * {@code excludeAgentId} and rows without a usable host task id).
     */
    public static List<String> otherLiveRemoteAgentIds(Session session, String excludeAgentId) {
        if (session == null || session.getSessionId() == null) {
            return List.of();
        }
        String json = JniAgentSessionApi.nativeOtherLiveRemoteAgentIds(
                session.getSessionId(), excludeAgentId);
        if (json == null || json.isBlank()) {
            return List.of();
        }
        return parseStringList(json);
    }

    /**
     * 把 rust 返回的 JSON 数组解析成字符串列表。
     *
     * @param json rust 返回的 JSON 文本
     * @return 解析出的字符串列表；解析失败时返回空列表
     */
    private static List<String> parseStringList(String json) {
        try {
            return MAPPER.readValue(json, new com.fasterxml.jackson.core.type.TypeReference<List<String>>() {
            });
        } catch (JsonProcessingException ignored) {
            return List.of();
        }
    }

    /** Test / fixture helper: register a live open in-flight row (rust-backed). */
    public static void registerLiveOpenForTests(Session session, LiveOpenRegistration registration) {
        String callId = registration.callId();
        String toolName = registration.toolName();
        String userQuery = registration.userQuery();
        String hostTaskId = registration.hostTaskId();
        int uaTurnSeq = registration.uaTurnSeq();
        if (session == null || session.getSessionId() == null) {
            return;
        }
        JniAgentSessionApi.nativeRegisterLiveOpenForTests(new Object[] {
                session.getSessionId(), callId, toolName, userQuery, hostTaskId, uaTurnSeq});
    }

    /** Test helper: clear live in-flight rows for a session (rust-backed). */
    public static void clearLiveOpenForTests(String sessionId) {
        JniAgentSessionApi.nativeClearLiveOpenForTests(sessionId);
    }

    /** Same map as the rust background-delegation handoff force-finish result. */
    public static Map<String, Object> handoffForceFinishResult() {
        String json = JniAgentSessionApi.nativeHandoffForceFinishResult();
        if (json == null || json.isBlank()) {
            return Map.of();
        }
        try {
            Map<String, Object> map = MAPPER.readValue(
                    json, new com.fasterxml.jackson.core.type.TypeReference<Map<String, Object>>() {
                    });
            return map != null ? map : Map.of();
        } catch (JsonProcessingException ignored) {
            return Map.of();
        }
    }

    /**
     * Publish a synthetic background-delegation completion through the rust
     * controller. The {@code agent} is the demo duplex host (its JNI handle
     * routes the publish); no-op when it is not a live {@link DuplexReActAgent}.
     */
    public static void publishBackgroundCompletion(
            Object agent,
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload) {
        if (!(agent instanceof DuplexReActAgent duplex) || session == null || payload == null) {
            return;
        }
        if (duplex.jniAgentHandle() == null) {
            return;
        }
        try {
            String json = MAPPER.writeValueAsString(payload.toMap());
            duplex.jniAgentHandle().publishBackgroundComplete(session.getSessionId(), json);
        } catch (JsonProcessingException ignored) {
            // best-effort publish
        }
    }

    /** Best-effort lookup of the host SA MCP async result sink (for sticky UI publish). */
    public static McpAsyncTaskResultSink resolveMcpAsyncResultSink() {
        return resolveMcpAsyncResultSink("system-agent");
    }

    /**
     * Best-effort lookup of the host agent's MCP async result sink (for sticky UI publish).
     *
     * @param hostAgentId resource-mgr agent id of the duplex host (e.g. demo {@code system-agent})
     */
    public static McpAsyncTaskResultSink resolveMcpAsyncResultSink(String hostAgentId) {
        if (hostAgentId == null || hostAgentId.isBlank()) {
            throw new IllegalStateException("resolveMcpAsyncResultSink() returned no value");
        }
         {
            Object agent = Runner.resourceMgr().getAgent(hostAgentId);
            if (agent instanceof DuplexReActAgent duplex
                    && duplex.getAbilityManager() instanceof DuplexAbilityManager ability) {
                return ability.getMcpAsyncTaskResultSink();
            }
        } 
        throw new IllegalStateException("resolveMcpAsyncResultSink() returned no value");
    }

    private DuplexDelegationSession() {
    }

    /**
     * Read-only view of the current pending remote row from the rust session
     * state, or {@code null} when nothing is stored.
     */
    public static PendingRemoteView pending(Session session) {
        if (!(session instanceof AgentSessionApi agentSession)) {
            throw new IllegalStateException("pending() returned no value");
        }
        String json = JniAgentSessionApi.nativeGetStateBySessionId(
                agentSession.getSessionId(), PENDING_STATE_KEY);
        if (json == null || json.isBlank() || "null".equals(json.trim())) {
            throw new IllegalStateException("pending() returned no value");
        }
        Map<String, Object> map = readState(json);
        if (map == null || map.isEmpty()) {
            throw new IllegalStateException("pending() returned no value");
        }
        String remoteAgentId = stringOrNull(map.get("remote_agent_id"));
        if (remoteAgentId == null) {
            throw new IllegalStateException("pending() returned no value");
        }
        return new PendingRemoteView(
                remoteAgentId,
                stringOrNull(map.get("child_conversation_id")),
                stringOrNull(map.get("remote_base_url")),
                stringOrNull(map.get("a2a_task_id")),
                stringOrNull(map.get("mcp_task_id")),
                stringOrNull(map.get("pending_prompt")),
                booleanValue(map.get("async_mcp_in_flight")));
    }

    /** Stable child conversation id for a host session + remote agent. */
    public static String childConversationId(String hostSessionId, String agentId) {
        if (hostSessionId == null || hostSessionId.isBlank()) {
            return agentId;
        }
        if (agentId == null || agentId.isBlank()) {
            return hostSessionId;
        }
        return hostSessionId + DELEGATE_SESSION_INFIX + agentId;
    }

    /** True when {@code sessionId} is a DA child conversation ({@code …:delegate:…}). */
    public static boolean isDelegateSessionId(String sessionId) {
        return sessionId != null && sessionId.contains(DELEGATE_SESSION_INFIX);
    }

    private static Map<String, Object> readState(String json) {
        try {
            return MAPPER.readValue(json, new TypeReference<Map<String, Object>>() {
            });
        } catch (JsonProcessingException ignored) {
            return new LinkedHashMap<>();
        }
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        String text = String.valueOf(value).trim();
        if (text.isEmpty()) {
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        return text;
    }

    private static boolean booleanValue(Object value) {
        if (value instanceof Boolean bool) {
            return bool;
        }
        if (value == null) {
            return false;
        }
        return Boolean.parseBoolean(String.valueOf(value));
    }
}