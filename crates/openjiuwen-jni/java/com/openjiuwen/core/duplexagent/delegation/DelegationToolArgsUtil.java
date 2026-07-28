/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.Map;

final class DelegationToolArgsUtil {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private DelegationToolArgsUtil() {
    }

    static Map<String, Object> parseArgs(Object toolArgs) {
        if (toolArgs instanceof Map<?, ?> map) {
            Map<String, Object> normalized = new LinkedHashMap<>();
            map.forEach((key, value) -> normalized.put(String.valueOf(key), value));
            return normalized;
        }
        if (toolArgs instanceof String json && !json.isBlank()) {
            try {
                Map<String, Object> parsed = MAPPER.readValue(json, new TypeReference<>() {
                });
                return parsed != null ? parsed : new LinkedHashMap<>();
            } catch (JsonProcessingException ignored) {
                return new LinkedHashMap<>();
            }
        }
        return new LinkedHashMap<>();
    }

    static String toJson(Map<String, Object> args) {
        try {
            return MAPPER.writeValueAsString(args != null ? args : Map.of());
        } catch (JsonProcessingException e) {
            throw new IllegalArgumentException("Failed to serialize tool args", e);
        }
    }
}
