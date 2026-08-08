/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.schema;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.fasterxml.jackson.databind.json.JsonMapper;

/**
 * Shared JSON mappers for the rust bridge — the single uniform serialization
 * config across languages (rule: wire keys are snake_case, rust defines the
 * contract, each language adapts via its serializer).
 *
 * <p>{@link #SNAKE} is the one SNAKE_CASE mapper every bridge-facing module
 * uses: java camelCase POJO fields serialize to / deserialize from rust
 * snake_case wire keys automatically, no per-field {@code @JsonProperty}.
 * (Formerly each module held its own instance — duplex {@code SNAKE_MAPPER}
 * and {@code JniMcpClient.MAPPER} — merged here into one shared config.)
 */
public final class BridgeMappers {

    private BridgeMappers() {
    }

    /** SNAKE_CASE ObjectMapper for the rust bridge (thread-safe, shared). */
    public static final ObjectMapper SNAKE = JsonMapper.builder()
            .propertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE)
            .build();
}
