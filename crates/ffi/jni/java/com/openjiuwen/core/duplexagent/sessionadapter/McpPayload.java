package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.*;
import com.openjiuwen.jni.JniSession;
import java.util.*;

/** 应用缺失参数的默认值并验证服务声明的 schema。 */
public final class McpPayload {
    /** 工具名到调用级 Schema 映射的元数据键。 */
    public static final String INPUT_SCHEMA_META_KEY = "_input_schema";

    /** 只取当前工具非空且键为字符串的 Schema，不向 JNI 传递其他调用元数据。 */
    public static Optional<Map<String,Object>> requestSchema(Map<String,?> metadata, String tool) {
        if (metadata == null || !(metadata.get(INPUT_SCHEMA_META_KEY) instanceof Map<?,?> byTool)) {
            return Optional.empty();
        }
        if (!(byTool.get(tool) instanceof Map<?,?> schema) || schema.isEmpty()) {
            return Optional.empty();
        }
        return copySchema(schema);
    }

    private static Optional<Map<String,Object>> copySchema(Map<?,?> schema) {
        var result = new LinkedHashMap<String,Object>();
        for (var field : schema.entrySet()) {
            if (!(field.getKey() instanceof String key)) {
                return Optional.empty();
            }
            result.put(key, field.getValue());
        }
        return Optional.of(result);
    }

    /** 以调用级 Schema 为先，校验失败不退回注册卡。 */
    public Optional<String> prepare(String tool, Map<String,?> metadata, Map<String,Object> registered, String json) {
        return prepare(requestSchema(metadata, tool).orElse(registered), json);
    }

    static final Gson ARGUMENTS = new GsonBuilder().disableHtmlEscaping().serializeNulls()
            .setObjectToNumberStrategy(ToNumberPolicy.BIG_DECIMAL).create();

    public Optional<String> prepare(Map<String,Object> schema, String json) {
        return Optional.ofNullable(JniSession.sync(0, "prepare", Map.of("schema", schema, "json", json), String.class));
    }
}
