package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.*;
import com.openjiuwen.jni.JniSession;
import java.util.*;

/** 应用缺失参数的默认值并验证服务声明的 schema。 */
public final class McpPayload {
    static final Gson ARGUMENTS = new GsonBuilder().disableHtmlEscaping().serializeNulls()
            .setObjectToNumberStrategy(ToNumberPolicy.BIG_DECIMAL).create();

    public Optional<String> prepare(Map<String,Object> schema, String json) {
        return Optional.ofNullable(JniSession.sync(0, "prepare", Map.of("schema", schema, "json", json), String.class));
    }
}
