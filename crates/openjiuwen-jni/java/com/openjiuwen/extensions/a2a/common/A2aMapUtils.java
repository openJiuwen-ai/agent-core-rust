/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Shared helpers for loosely typed A2A map payloads.
 */
public final class A2aMapUtils {

    private A2aMapUtils() {
    }

    public static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            result.put(String.valueOf(entry.getKey()), entry.getValue());
        }
        return result;
    }

    public static Map<String, Object> mapOrEmpty(Object value) {
        if (value instanceof Map<?, ?> map) {
            return stringifyKeys(map);
        }
        return Map.of();
    }

    public static String stringOrNull(Object value) {
        return value == null ? null : String.valueOf(value);
    }

    public static String stringOrDefault(Object value, String defaultValue) {
        if (value == null) {
            return defaultValue;
        }
        String text = String.valueOf(value);
        return text.isBlank() ? defaultValue : text;
    }

    public static List<String> stringList(Object value) {
        if (!(value instanceof List<?> list)) {
            return List.of();
        }
        List<String> result = new ArrayList<>();
        for (Object item : list) {
            if (item != null) {
                result.add(String.valueOf(item));
            }
        }
        return result;
    }

    public static String firstNonBlank(String... values) {
        for (String value : values) {
            if (value != null && !value.isBlank()) {
                return value;
            }
        }
        return null;
    }

    public static String extractTextFromParts(Object rawParts) {
        if (rawParts instanceof String rawString) {
            return rawString.isBlank() ? null : rawString;
        }
        if (!(rawParts instanceof Collection<?> parts)) {
            return null;
        }
        StringBuilder builder = new StringBuilder();
        for (Object part : parts) {
            if (part instanceof String text && !text.isBlank()) {
                if (!builder.isEmpty()) {
                    builder.append('\n');
                }
                builder.append(text);
                continue;
            }
            if (part instanceof Map<?, ?> partMap) {
                Map<String, Object> normalized = stringifyKeys(partMap);
                Object text = firstNonBlank(
                        stringOrNull(normalized.get("text")),
                        stringOrNull(normalized.get("TEXT")),
                        stringOrNull(normalized.get("content")));
                if (text != null) {
                    if (!builder.isEmpty()) {
                        builder.append('\n');
                    }
                    builder.append(text);
                }
            }
        }
        return builder.isEmpty() ? null : builder.toString();
    }

    public static boolean hasTextParts(Object rawParts) {
        String text = extractTextFromParts(rawParts);
        return text != null && !text.isBlank();
    }
}
