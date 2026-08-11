/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.Map;

/**
 * Logs A2A client/server request and response payloads as JSON for protocol verification.
 * <p>
 * Prefer {@code [A2A-MSG]} for end-to-end "assembled" traffic (SA↔DA complete messages).
 * Keep {@code [A2A-JSON]} for wire/stream diagnostics; report tooling may ignore stream fragments.
 *
 * <p>Kept in sync with openjiuwen_extension {@code A2aJsonTraceLog} so the JNI native
 * client path produces the same first-class HTML A2A tab markers as pure Java.
 */
public final class A2aJsonTraceLog {

    private static final Logger LOG = LoggerFactory.getLogger(A2aJsonTraceLog.class);
    private static final int MAX_LOG_CHARS = 16_384;
    /** Assembled SA↔DA messages (POI lists etc.) need a higher ceiling than stream crumbs. */
    private static final int MAX_ASSEMBLED_LOG_CHARS = 262_144;

    private A2aJsonTraceLog() {
    }

    /**
     * DA view of SA→DA: inbound A2A message after SDK parse + openJiuwen inputs assembly.
     */
    public static void logAssembledSaToDa(
            String taskId,
            String contextId,
            Map<String, Object> a2aMessage,
            Map<String, Object> inputs) {
        Map<String, Object> payload = new java.util.LinkedHashMap<>();
        if (a2aMessage != null) {
            payload.put("message", a2aMessage);
        }
        if (inputs != null) {
            payload.put("inputs", inputs);
        }
        String messageId = "";
        if (a2aMessage != null && a2aMessage.get("message_id") != null) {
            messageId = String.valueOf(a2aMessage.get("message_id"));
        }
        LOG.info(
                "[A2A-MSG] SA→DA view=DA-assembled taskId={} contextId={} messageId={} payload={}",
                nullToEmpty(taskId),
                nullToEmpty(contextId),
                nullToEmpty(messageId),
                toJson(payload, MAX_ASSEMBLED_LOG_CHARS));
    }

    /**
     * SA view of SA→DA: outbound message at client send (before stream events assign taskId).
     */
    public static void logAssembledSaToDaOutbound(
            String agentName,
            String taskId,
            String contextId,
            String messageId,
            Object sdkMessage) {
        LOG.info(
                "[A2A-MSG] SA→DA view=SA-outbound agent={} taskId={} contextId={} messageId={} payload={}",
                nullToEmpty(agentName),
                nullToEmpty(taskId),
                nullToEmpty(contextId),
                nullToEmpty(messageId),
                toJson(sdkMessage, MAX_ASSEMBLED_LOG_CHARS));
    }

    /**
     * SA view of DA→SA: client-side merger result after consuming the A2A stream.
     */
    public static void logAssembledDaToSa(
            String agentName, String taskId, Map<String, Object> merged) {
        LOG.info(
                "[A2A-MSG] DA→SA view=SA-merged agent={} taskId={} payload={}",
                nullToEmpty(agentName),
                nullToEmpty(taskId),
                toJson(merged, MAX_ASSEMBLED_LOG_CHARS));
    }

    /**
     * SA view of DA→SA mid-stream: each progress/status artifact as SA receives it.
     */
    public static void logAssembledDaToSaDelta(
            String agentName, String taskId, Map<String, Object> delta) {
        String textPreview = oneLinePreview(extractDeltaTextPreview(delta), 240);
        LOG.info(
                "[A2A-MSG] DA→SA view=SA-delta agent={} taskId={} text={} payload={}",
                nullToEmpty(agentName),
                nullToEmpty(taskId),
                textPreview,
                toJson(delta, MAX_ASSEMBLED_LOG_CHARS));
    }

    @SuppressWarnings("unchecked")
    private static String extractDeltaTextPreview(Map<String, Object> delta) {
        if (delta == null) {
            return "";
        }
        Object output = delta.get("output");
        if (output instanceof String s && !s.isBlank()) {
            return s.trim();
        }
        Object artifacts = delta.get("artifacts");
        if (!(artifacts instanceof java.util.List<?> list)) {
            return "";
        }
        StringBuilder sb = new StringBuilder();
        for (Object item : list) {
            if (!(item instanceof Map<?, ?> raw)) {
                continue;
            }
            Map<String, Object> art = (Map<String, Object>) raw;
            Object parts = art.get("parts");
            if (parts instanceof java.util.List<?> partList) {
                for (Object part : partList) {
                    if (part instanceof Map<?, ?> partMap) {
                        Object t = partMap.get("text");
                        if (t instanceof String ts && !ts.isBlank()) {
                            if (sb.length() > 0) {
                                sb.append('\n');
                            }
                            sb.append(ts.trim());
                        }
                    }
                }
            }
            if (sb.length() == 0) {
                Object meta = art.get("metadata");
                if (meta instanceof Map<?, ?> metaMap) {
                    Object message = metaMap.get("message");
                    if (message instanceof String m && !m.isBlank()) {
                        sb.append(m.trim());
                    }
                }
            }
        }
        return sb.toString();
    }

    private static String oneLinePreview(String text, int maxChars) {
        if (text == null || text.isBlank()) {
            return "";
        }
        String one = text.replace('\r', ' ').replace('\n', ' ').replaceAll("\\s+", " ").trim();
        if (one.length() <= maxChars) {
            return one;
        }
        return one.substring(0, Math.max(0, maxChars - 1)) + "…";
    }

    public static void logClientRequest(String agentName, Map<String, Object> request) {
        LOG.info("[A2A-JSON] client >>> agent={}, openjiuwen-request={}",
                agentName, toJson(request));
    }

    public static void logClientSdkMessage(String agentName, Object message) {
        LOG.info("[A2A-JSON] client >>> agent={}, sdk-message={}",
                agentName, toJson(message));
    }

    public static void logClientResponse(String agentName, int eventIndex, Map<String, Object> event) {
        LOG.info("[A2A-JSON] client <<< agent={}, event#{}={}",
                agentName, eventIndex, toJson(event));
    }

    public static void logServerRequest(String body) {
        LOG.info("[A2A-JSON] server <<< jsonrpc-request={}", truncate(body, MAX_LOG_CHARS));
    }

    public static void logServerResponse(boolean streaming, int eventIndex, Object response) {
        if (streaming) {
            LOG.info("[A2A-JSON] server >>> jsonrpc-stream-event#{}={}",
                    eventIndex, toJson(response));
        } else {
            LOG.info("[A2A-JSON] server >>> jsonrpc-response={}", toJson(response));
        }
    }

    public static void logServerError(Object errorResponse) {
        LOG.warn("[A2A-JSON] server >>> jsonrpc-error={}", toJson(errorResponse));
    }

    private static String nullToEmpty(String value) {
        return value == null ? "" : value;
    }

    private static String toJson(Object value) {
        return toJson(value, MAX_LOG_CHARS);
    }

    private static String toJson(Object value, int maxChars) {
        if (value == null) {
            return "null";
        }
        try {
            return truncate(JsonUtil.toJson(value), maxChars);
        } catch (JsonProcessingException e) {
            return truncate(String.valueOf(value), maxChars);
        }
    }

    private static String truncate(String text, int maxChars) {
        if (text == null) {
            return "null";
        }
        if (text.length() <= maxChars) {
            return text;
        }
        return text.substring(0, maxChars)
                + "...(truncated, totalChars="
                + text.length()
                + ")";
    }
}
