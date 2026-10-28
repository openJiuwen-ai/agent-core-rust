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

    private ToolCallInputsNormalizer() {
    }

    static ToolCallInputs normalize(ToolCallInputs inputs, Gson gson) {
        if (inputs == null || gson == null) {
            return inputs;
        }
        Object raw = inputs.getToolResult();
        if (raw == null) {
            return inputs;
        }
        if (isA2aMergedEnvelope(raw)) {
            // SA-side rails consume the structured merged map (result_type /
            // output / task_id / sessionId). Leave it as-is.
            return inputs;
        }
        Object body = unwrapResultEnvelope(raw, gson);
        String asJsonString = toJsonString(body, gson);
        if (asJsonString == null) {
            return inputs;
        }
        inputs.setToolResult(asJsonString);
        ToolMessage msg = inputs.getToolMsg();
        if (msg != null) {
            Object content = msg.getContent();
            if (content == null
                    || content == raw
                    || looksLikeMapDump(content)
                    || sameEnvelope(content, raw)) {
                msg.setContent(asJsonString);
            }
        }
        return inputs;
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
        if (raw instanceof String s) {
            String trimmed = s.trim();
            if (trimmed.isEmpty()) {
                return raw;
            }
            try {
                JsonElement el = JsonParser.parseString(trimmed);
                if (el != null && el.isJsonObject()) {
                    return unwrapJsonObject(el.getAsJsonObject(), gson);
                }
            } catch (RuntimeException ignored) {
                // keep original string
            }
            return raw;
        }
        if (raw instanceof Map<?, ?> map) {
            if (map.containsKey("toolResponse") || map.containsKey("places")) {
                return raw;
            }
            Object inner = map.get("result");
            if (inner == null) {
                return raw;
            }
            if (inner instanceof String innerStr) {
                return unwrapResultEnvelope(innerStr, gson);
            }
            if (inner instanceof Map<?, ?> || inner instanceof List<?>) {
                return inner;
            }
            return inner;
        }
        return raw;
    }

    private static Object unwrapJsonObject(JsonObject obj, Gson gson) {
        if (obj.has("toolResponse") || obj.has("places")) {
            return gson.fromJson(obj, Object.class);
        }
        if (!obj.has("result")) {
            return gson.fromJson(obj, Object.class);
        }
        JsonElement inner = obj.get("result");
        if (inner == null || inner.isJsonNull()) {
            return gson.fromJson(obj, Object.class);
        }
        if (inner.isJsonPrimitive() && inner.getAsJsonPrimitive().isString()) {
            return unwrapResultEnvelope(inner.getAsString(), gson);
        }
        if (inner.isJsonObject()) {
            return unwrapJsonObject(inner.getAsJsonObject(), gson);
        }
        return gson.fromJson(inner, Object.class);
    }

    private static String toJsonString(Object body, Gson gson) {
        if (body == null) {
            return null;
        }
        if (body instanceof String s) {
            return s;
        }
        try {
            return gson.toJson(body);
        } catch (RuntimeException e) {
            System.err.println("ToolCallInputsNormalizer.toJsonString failed: " + e.getMessage());
            return null;
        }
    }
}
