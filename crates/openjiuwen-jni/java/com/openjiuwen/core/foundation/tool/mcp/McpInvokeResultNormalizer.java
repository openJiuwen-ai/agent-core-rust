/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp;

import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Normalizes raw MCP client tool results into compact invoke content and optional response meta.
 */
public final class McpInvokeResultNormalizer {

    private McpInvokeResultNormalizer() {
    }

    /**
     * Normalized MCP tool output for {@link McpTool#invoke}.
     *
     * @param content      flattened tool content for LLM-facing {@code result}
     * @param responseMeta optional MCP response {@code _meta}
     */
    public record Normalized(Object content, Map<String, Object> responseMeta) {
    }

    /**
     * Normalizes a raw {@link McpClient#callTool} return value.
     *
     * @param rawFromClient value returned by the MCP client
     * @return flattened content and optional response meta
     */
    public static Normalized normalize(Object rawFromClient) {
        if (rawFromClient instanceof Map<?, ?> rawMap) {
            Map<String, Object> responseMeta = extractResponseMetaFromNormalized(rawMap);
            Object content = extractToolResultContent(rawFromClient);
            return new Normalized(content, responseMeta);
        }
        return new Normalized(rawFromClient, Map.of());
    }

    /**
     * Extracts MCP response {@code _meta} from a normalized tool result map.
     *
     * @param normalized normalized tool result map
     * @return response meta map, or empty map when absent
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> extractResponseMetaFromNormalized(Map<?, ?> normalized) {
        if (normalized == null || normalized.isEmpty()) {
            return Map.of();
        }
        Object meta = normalized.get("_meta");
        if (!(meta instanceof Map<?, ?> metaMap) || metaMap.isEmpty()) {
            return Map.of();
        }
        Map<String, Object> copy = new LinkedHashMap<>();
        metaMap.forEach((key, value) -> copy.put(String.valueOf(key), value));
        return Map.copyOf(copy);
    }

    /**
     * Returns compact tool content from an MCP tool result payload.
     *
     * @param toolResult raw or normalized MCP tool result
     * @return flattened content value
     */
    @SuppressWarnings("unchecked")
    public static Object extractToolResultContent(Object toolResult) {
        if (!(toolResult instanceof Map<?, ?> resultMap)) {
            return toolResult;
        }
        Object rawContent = resultMap.get("content");
        if (!(rawContent instanceof List<?> content) || content.isEmpty()) {
            Object text = resultMap.get("text");
            return text != null ? text : toolResult;
        }

        Object item = content.get(content.size() - 1);
        Map<String, Object> itemMap = toStringMap(item);
        if (itemMap.isEmpty()) {
            return item != null ? item.toString() : null;
        }
        Object text = itemMap.get("text");
        if (text != null) {
            return text;
        }

        Object mimeType = itemMap.getOrDefault("mimeType", itemMap.get("mime_type"));
        Object data = itemMap.get("data");
        if (data != null) {
            if (mimeType != null && String.valueOf(mimeType).startsWith("image/")) {
                return "[image content: " + mimeType + ", " + String.valueOf(data).length() + " base64 chars]";
            }
            return data;
        }
        if (item instanceof Map<?, ?>) {
            Map<String, Object> dumped = new LinkedHashMap<>(itemMap);
            dumped.remove("data");
            return Collections.unmodifiableMap(dumped);
        }
        return item.toString();
    }

    private static Map<String, Object> toStringMap(Object item) {
        if (!(item instanceof Map<?, ?> map)) {
            return Map.of();
        }
        Map<String, Object> result = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            result.put(String.valueOf(entry.getKey()), entry.getValue());
        }
        return result;
    }
}
