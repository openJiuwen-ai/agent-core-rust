/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.google.gson.Gson;
import com.google.gson.reflect.TypeToken;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;

import java.lang.reflect.Type;
import java.util.Map;

/**
 * JNI helper: Rust {@code JniMcpAsyncTaskResultSink} calls into the demo
 * {@link McpAsyncTaskResultSink} with JSON payloads (Map-shaped).
 */
public final class JniMcpAsyncTaskResultSinkBridge {

    private static final Gson GSON = new Gson();
    private static final Type MAP_TYPE = new TypeToken<Map<String, Object>>() {
    }.getType();

    private JniMcpAsyncTaskResultSinkBridge() {
    }

    public static void publish(McpAsyncTaskResultSink sink, String sessionId, String dataJson) {
        if (sink == null || sessionId == null) {
            return;
        }
         {
            Map<String, Object> data = GSON.fromJson(dataJson != null ? dataJson : "{}", MAP_TYPE);
            if (data == null) {
                data = Map.of();
            }
            Object stage = data.get("stage");
            Loggers.AGENT.info(
                    "[BARGE-ATTR] jni_sink_publish sessionId={} stage={} keys={}",
                    sessionId,
                    stage,
                    data.keySet());
            sink.publish(sessionId, data);
        } 
    }

    public static void publishError(McpAsyncTaskResultSink sink, String sessionId, String message) {
        if (sink == null || sessionId == null) {
            return;
        }
         {
            sink.publishError(sessionId, new RuntimeException(message != null ? message : "error"));
        } 
    }

    public static void close(McpAsyncTaskResultSink sink, String sessionId) {
        if (sink == null || sessionId == null) {
            return;
        }
         {
            sink.close(sessionId);
        } 
    }
}
