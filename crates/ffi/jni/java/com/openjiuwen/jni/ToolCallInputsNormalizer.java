/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.google.gson.Gson;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;

import java.util.List;
import java.util.Map;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Normalize JNI {@link ToolCallInputs#getToolResult()} for Java rails that parse
 * with {@code ObjectMapper.readTree(String.valueOf(result))} (e.g. demo
 * {@code CmsPoiCaptureRail}).
 *
 * <p>Rust MCP often stores {@code {"result": "<duplex json>"}} or
 * {@code {"result": {toolResponse:...}}}. Gson turns that into a {@code Map};
 * {@code String.valueOf(map)} is not JSON → rails failClosed and poison A2A/U*
 * with {@code Context Hub register-tprime failed}. In-process Java typically
 * already hands rails a JSON string / duplex body.
 *
 * <p>After normalize, {@code toolResult} is a JSON <em>string</em> of the duplex
 * body ({@code toolResponse}/{@code places}) when an MCP {@code result} envelope
 * was present.
 *
 * <p>But the stringification is shape-aware: a remote-agent A2A merged envelope
 * ({@code artifacts}/{@code output}/{@code result_type}/{@code task_id}/...) is
 * <em>kept as a {@code Map}</em> so SA-side rails that require
 * {@code result instanceof Map} (gold {@code RemoteAgentDelegationRail} /
 * {@code SurfaceNotifySaMsgOutputRail} / {@code CmsRemoteRefBindingRail}, all on
 * the AFTER_TOOL_CALL event) see the same structured shape they get in-process
 * Java. Stringifying it made them bail at {@code reason=no_map_result} →
 * {@code savePending} never fired → SA re-issued the subtask (duplicate
 * {@code Navi Agent} boxes) and {@code navi_search@N} never bound.
 */
final class ToolCallInputsNormalizer {
    private static final Logger LOG = LoggerFactory.getLogger(ToolCallInputsNormalizer.class);
    private ToolCallInputsNormalizer() {
    }

    static ToolCallInputs normalize(ToolCallInputs inputs, Gson gson) {
        if (inputs == null || gson == null) {
            return inputs;
        }
        Object raw = inputs.getToolResult();
        String asJsonString = raw == null || isA2aMergedEnvelope(raw)
                ? null
                : toJsonString(unwrapResultEnvelope(raw, gson), gson);
        if (asJsonString != null) {
            applyNormalizedResult(inputs, raw, asJsonString);
        }
        return inputs;
    }

    /**
     * 把归一化后的 JSON 字符串写回工具结果，并同步覆盖仍然沿用旧信封形态的 msg.content。
     *
     * @param inputs       被就地改写的工具调用入参
     * @param raw          归一化前的原始结果
     * @param asJsonString 归一化后的 JSON 字符串
     */
    private static void applyNormalizedResult(ToolCallInputs inputs, Object raw, String asJsonString) {
        inputs.setToolResult(asJsonString);
        ToolMessage msg = inputs.getToolMsg();
        if (msg == null) {
            return;
        }
        Object content = msg.getContent();
        boolean sameAsSource = content == null || content == raw || sameEnvelope(content, raw);
        if (sameAsSource || looksLikeMapDump(content)) {
            msg.setContent(asJsonString);
        }
    }

    /**
     * A2A merged remote-agent result: {@code {artifacts, metadata, output,
     * result_type, status, task_id, remote_base_url}} — produced by
     * {@code A2aEventResultMerger} on the SA side. Never stringify: the SA
     * delegation rails pattern-match {@code result instanceof Map}.
     */
    private static boolean isA2aMergedEnvelope(Object raw) {
        if (!(raw instanceof Map<?, ?> map)) {
            return false;
        }
        return map.containsKey("result_type") || map.containsKey("artifacts");
    }

    private static boolean looksLikeMapDump(Object content) {
        String s = String.valueOf(content);
        return s.startsWith("{result=") || s.startsWith("{toolResponse=");
    }

    private static boolean sameEnvelope(Object content, Object raw) {
        return content != null && String.valueOf(content).equals(String.valueOf(raw));
    }

    /**
     * Peel MCP {@code result} wrapper; leave duplex / places bodies intact.
     */
    @SuppressWarnings("unchecked")
    static Object unwrapResultEnvelope(Object raw, Gson gson) {
        if (raw instanceof String text) {
            return unwrapJsonText(text, gson);
        }
        if (raw instanceof Map<?, ?> map) {
            return unwrapMapEnvelope(map, raw, gson);
        }
        return raw;
    }

    /**
     * 解开字符串形态的 MCP {@code result} 信封；不是 JSON 对象时原样返回原字符串。
     *
     * @param text 原始字符串结果
     * @param gson 用于把 JSON 对象转换成 Java 结构的 Gson 实例
     * @return 解信封后的 body，或原字符串
     */
    private static Object unwrapJsonText(String text, Gson gson) {
        String trimmed = text.trim();
        if (trimmed.isEmpty()) {
            return text;
        }
        JsonElement el = JsonParser.parseString(trimmed);
        return el != null && el.isJsonObject() ? unwrapJsonObject(el.getAsJsonObject(), gson) : text;
    }

    /**
     * 解开 Map 形态的 MCP {@code result} 信封；没有信封时原样返回。
     *
     * @param map  原始的 Map 结果
     * @param raw  原始结果对象（解不开时回退返回）
     * @param gson 用于后续解析的 Gson 实例
     * @return 信封内的 body，或原结果
     */
    private static Object unwrapMapEnvelope(Map<?, ?> map, Object raw, Gson gson) {
        Object inner = map.get("result");
        boolean hasBody = map.containsKey("toolResponse") || map.containsKey("places");
        if (hasBody || inner == null) {
            return raw;
        }
        return inner instanceof String innerStr ? unwrapResultEnvelope(innerStr, gson) : inner;
    }

    /**
     * 解开 JSON 对象形态的 MCP {@code result} 信封。
     *
     * @param obj  JSON 对象
     * @param gson 用于把 JSON 对象转换成 Java 结构的 Gson 实例
     * @return 信封内的 body，或整个对象本身
     */
    private static Object unwrapJsonObject(JsonObject obj, Gson gson) {
        JsonElement inner = obj.get("result");
        boolean hasBody = obj.has("toolResponse") || obj.has("places");
        boolean hasResultBody = obj.has("result") && inner != null && !inner.isJsonNull();
        if (hasBody || !hasResultBody) {
            return gson.fromJson(obj, Object.class);
        }
        if (inner.isJsonPrimitive() && inner.getAsJsonPrimitive().isString()) {
            return unwrapResultEnvelope(inner.getAsString(), gson);
        }
        return inner.isJsonObject()
                ? unwrapJsonObject(inner.getAsJsonObject(), gson)
                : gson.fromJson(inner, Object.class);
    }

    private static String toJsonString(Object body, Gson gson) {
        if (body == null) {
            throw new IllegalStateException("toJsonString() returned no value");
        }
        if (body instanceof String s) {
            return s;
        }
         {
            return gson.toJson(body);
        } 
    }
}
