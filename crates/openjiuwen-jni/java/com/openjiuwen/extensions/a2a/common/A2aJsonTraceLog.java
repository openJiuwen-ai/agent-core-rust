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
 */
public final class A2aJsonTraceLog {

    private static final Logger LOG = LoggerFactory.getLogger(A2aJsonTraceLog.class);
    private static final int MAX_LOG_CHARS = 16_384;

    private A2aJsonTraceLog() {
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
        LOG.info("[A2A-JSON] server <<< jsonrpc-request={}", truncate(body));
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

    private static String toJson(Object value) {
        if (value == null) {
            return "null";
        }
        try {
            return truncate(JsonUtil.toJson(value));
        } catch (JsonProcessingException e) {
            return String.valueOf(value);
        }
    }

    private static String truncate(String text) {
        if (text == null) {
            return "null";
        }
        if (text.length() <= MAX_LOG_CHARS) {
            return text;
        }
        return text.substring(0, MAX_LOG_CHARS)
                + "...(truncated, totalChars="
                + text.length()
                + ")";
    }
}
