/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload;
import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;
import com.openjiuwen.core.duplexagent.schema.RemoteDelegationProgressPayload;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.jni.JniDuplexReActAgent;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Supplier;

/**
 * Thin-shell {@link DuplexControllerApi}: publish* is rust JNI only.
 */
public final class DuplexControllerApiProxy implements DuplexControllerApi {

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    private final Supplier<ControllerConfig> configSupplier;
    private final JniDuplexReActAgent jniAgent;

    public DuplexControllerApiProxy(
            Supplier<ControllerConfig> configSupplier,
            DuplexControllerApi ignoredPublishDelegate,
            JniDuplexReActAgent jniAgent,
            Runnable ignoredEnsureJavaOrchestration) {
        this(configSupplier, jniAgent);
    }

    public DuplexControllerApiProxy(
            Supplier<ControllerConfig> configSupplier,
            JniDuplexReActAgent jniAgent) {
        this.configSupplier = Objects.requireNonNull(configSupplier, "configSupplier");
        this.jniAgent = jniAgent;
    }

    @Override
    public ControllerConfig getConfig() {
        return configSupplier.get();
    }

    @Override
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload) {
        publishBackgroundDelegationComplete(session, payload, BackgroundCompletionQueryFormatter.DEFAULT);
    }

    @Override
    public void publishBackgroundDelegationComplete(
            AgentSessionApi session,
            BackgroundDelegationCompletionPayload payload,
            BackgroundCompletionQueryFormatter queryFormatter) {
        if (!jniPublish("background_complete", session, payload != null ? payload.toMap() : null,
                (sid, json) -> jniAgent.publishBackgroundComplete(sid, json))) {
            Loggers.AGENT.error(
                    "[duplex-runtime] publishBackgroundDelegationComplete failed (rust JNI required)");
        }
    }

    @Override
    public void publishRemoteDelegationProgress(
            AgentSessionApi session,
            RemoteDelegationProgressPayload payload) {
        if (!jniPublish("remote_progress", session, remoteProgressJsonMap(payload),
                (sid, json) -> jniAgent.publishRemoteProgress(sid, json))) {
            Loggers.AGENT.error(
                    "[duplex-runtime] publishRemoteDelegationProgress failed (rust JNI required)");
        }
    }

    @Override
    public void publishMcpAsyncTaskProgress(
            AgentSessionApi session,
            McpAsyncTaskProgressPayload payload) {
        if (!jniPublish("mcp_progress", session, payload != null ? payload.toNotifyMap() : null,
                (sid, json) -> jniAgent.publishMcpProgress(sid, json))) {
            Loggers.AGENT.error(
                    "[duplex-runtime] publishMcpAsyncTaskProgress failed (rust JNI required)");
        }
    }

    @FunctionalInterface
    private interface NativePublish {
        String call(String sessionId, String payloadJson);
    }

    private boolean jniPublish(
            String op,
            AgentSessionApi session,
            Map<String, Object> payloadMap,
            NativePublish nativeCall) {
        if (jniAgent == null || session == null || payloadMap == null) {
            return false;
        }
        String sessionId = session.getSessionId();
        if (sessionId == null || sessionId.isBlank()) {
            return false;
        }
        try {
            String result = nativeCall.call(sessionId, GSON.toJson(payloadMap));
            if (result != null && result.contains("\"result_type\":\"error\"")) {
                Loggers.AGENT.warning(
                        "[duplex-runtime] runtime=rust op=publish_{} error={}", op, result);
                return false;
            }
            Loggers.AGENT.info("[duplex-runtime] runtime=rust op=publish_{}", op);
            return true;
        } catch (RuntimeException e) {
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=rust op=publish_{} failed: {}", op, e.getMessage());
            return false;
        }
    }

    /** Flatten Java progress map into rust serde field names. */
    private static Map<String, Object> remoteProgressJsonMap(RemoteDelegationProgressPayload payload) {
        if (payload == null) {
            return null;
        }
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("sa_session_id", payload.getSaSessionId());
        map.put("stage", payload.getStage());
        if (payload.getMessage() != null) {
            map.put("message", payload.getMessage());
        }
        if (payload.getToolName() != null) {
            map.put("tool_name", payload.getToolName());
        }
        if (payload.getMcpTaskId() != null) {
            map.put("mcp_task_id", payload.getMcpTaskId());
        }
        if (payload.getCorrelationId() != null) {
            map.put("correlation_id", payload.getCorrelationId());
        }
        if (payload.getA2aTaskId() != null) {
            map.put("a2a_task_id", payload.getA2aTaskId());
        }
        if (payload.getCallId() != null) {
            map.put("call_id", payload.getCallId());
        }
        return map;
    }
}
