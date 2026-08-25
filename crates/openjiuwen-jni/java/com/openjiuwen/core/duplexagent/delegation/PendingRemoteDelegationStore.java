/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.jni.JniAgentSessionApi;

import java.util.Map;
import com.openjiuwen.core.duplexagent.schema.PendingRemoteDelegationKeys;

/**
 * Persists {@link PendingRemoteDelegation} on the host agent session global state.
 * <p>
 * Framework-internal store. Application / demo code must use
 * {@link com.openjiuwen.core.duplexagent.DuplexDelegationSession}.
 * <p>
 * The JVM session state is a local mirror (Phase 3c skeleton); the rust side
 * owns the authoritative state once the rust delegation rail runs, so {@link #get}
 * falls back to the rust session state via
 * {@link JniAgentSessionApi#nativeGetStateBySessionId}.
 */
public final class PendingRemoteDelegationStore {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private PendingRemoteDelegationStore() {
    }

    public static PendingRemoteDelegation get(Session session) {
        AgentSessionApi agentSession = asAgentSession(session);
        if (agentSession == null) {
            return null;
        }
        PendingRemoteDelegation fromState = PendingRemoteDelegation.fromMap(
                agentSession.getState(PendingRemoteDelegationKeys.STATE_KEY));
        if (fromState != null) {
            return fromState;
        }
        return getFromRust(agentSession);
    }

    /** Rust-side fallback: read the authoritative pending row from the rust session state. */
    private static PendingRemoteDelegation getFromRust(AgentSessionApi agentSession) {
        try {
            String json = JniAgentSessionApi.nativeGetStateBySessionId(
                    agentSession.getSessionId(), PendingRemoteDelegationKeys.STATE_KEY);
            if (json == null || json.isBlank() || "null".equals(json.trim())) {
                return null;
            }
            Map<String, Object> map = MAPPER.readValue(json, new TypeReference<Map<String, Object>>() {
            });
            return PendingRemoteDelegation.fromMap(map);
        } catch (Throwable ignored) {
            return null;
        }
    }

    public static void save(Session session, PendingRemoteDelegation delegation) {
        AgentSessionApi agentSession = asAgentSession(session);
        if (agentSession == null || delegation == null) {
            return;
        }
        agentSession.updateState(Map.of(PendingRemoteDelegationKeys.STATE_KEY, delegation.toMap()));
    }

    public static void clear(Session session) {
        AgentSessionApi agentSession = asAgentSession(session);
        if (agentSession == null) {
            return;
        }
        Map<String, Object> cleared = new java.util.HashMap<>();
        cleared.put(PendingRemoteDelegationKeys.STATE_KEY, null);
        agentSession.updateState(cleared);
    }

    public static boolean hasPendingForAgent(Session session, String agentId) {
        PendingRemoteDelegation pending = get(session);
        return pending != null
                && agentId != null
                && agentId.equalsIgnoreCase(pending.getRemoteAgentId());
    }

    public static String formatForPrompt(PendingRemoteDelegation delegation) {
        if (delegation == null) {
            return "";
        }
        return """
                【挂起的 remote 委派】
                - agent: %s
                - 待用户回答: %s
                - 规则:
                  - 用户在回答上述问题 → 再次调用 %s，query 传用户原话
                  - 用户换新目的地或同 agent 新任务 → 再次调用 %s，query 传新需求
                  - 用户换其它域（如财务）→ 调用相应 agent；旧委派完成后可能通过后台汇总通知
                """
                .formatted(
                        delegation.getRemoteAgentId(),
                        nullToEmpty(delegation.getPendingPrompt()),
                        delegation.getRemoteAgentId(),
                        delegation.getRemoteAgentId())
                .trim();
    }

    private static AgentSessionApi asAgentSession(Session session) {
        return session instanceof AgentSessionApi agentSession ? agentSession : null;
    }

    private static String nullToEmpty(String value) {
        return value == null ? "" : value;
    }
}
