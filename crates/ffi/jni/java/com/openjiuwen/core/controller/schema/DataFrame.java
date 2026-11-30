/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.schema;

import com.fasterxml.jackson.annotation.JsonIgnore;
import com.fasterxml.jackson.annotation.JsonSubTypes;
import com.fasterxml.jackson.annotation.JsonTypeInfo;

import java.util.Map;

/**
 * DataFrame sealed interface for transmitting different types of data in the controller.
 * <p>
 * Supported data types:
 * <ul>
 *   <li>{@link TextDataFrame} - text data</li>
 *   <li>{@link FileDataFrame} - file data (bytes or URI)</li>
 *   <li>{@link JsonDataFrame} - JSON format data</li>
 * </ul>
 * <p>
 * Mirrors Python's {@code DataFrame = Union[TextDataFrame, FileDataFrame, JsonDataFrame]}.
 *
 * <p>Jackson polymorphism for the rust bridge: the wire carries a {@code "type"}
 * tag ({@code {"type":"text",...}}), which {@code @JsonTypeInfo} dispatches to
 * the right record — this lets {@code BridgeMappers.SNAKE} deserialize frames
 * instead of hand-written {@code map.get} dispatch (upstream, class-3).
 */
@JsonTypeInfo(use = JsonTypeInfo.Id.NAME, property = "type")
@JsonSubTypes(value = {
        @JsonSubTypes.Type(value = DataFrame.TextDataFrame.class, name = "text"),
        @JsonSubTypes.Type(value = DataFrame.FileDataFrame.class, name = "file"),
        @JsonSubTypes.Type(value = DataFrame.JsonDataFrame.class, name = "json"),
})
public sealed interface DataFrame permits DataFrame.TextDataFrame, DataFrame.FileDataFrame, DataFrame.JsonDataFrame {

    /**
     * Get the data frame type.
     *
     * @return one of "text", "file", "json"
     */
    @JsonIgnore
    String getType();

    /**
     * Text data frame.
     */
    record TextDataFrame(String text) implements DataFrame {
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public String getType() {
            return "text";
        }
    }

    /**
     * File data frame supporting both bytes and URI.
     */
    record FileDataFrame(String name, String mimeType, byte[] bytes, String uri) implements DataFrame {
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public String getType() {
            return "file";
        }

        /**
         * Auto-generated for codecheck compliance.
         */
        public FileDataFrame(String name, String mimeType) {
            this(name, mimeType, null, null);
        }
    }

    /**
     * JSON format data frame.
     */
    record JsonDataFrame(Map<String, Object> data) implements DataFrame {
        @Override
        /**
         * Auto-generated for codecheck compliance.
         */
        public String getType() {
            return "json";
        }

        /**
         * Jackson creator: rust {@code Json { data: Value }} can carry a
         * non-object payload (scalar/array), which the record's Map field
         * cannot bind — wrap it as {@code {"value": <data>}} to preserve the
         * original hand-written hydrator behavior.
         */
        @com.fasterxml.jackson.annotation.JsonCreator
        static JsonDataFrame fromWire(@com.fasterxml.jackson.annotation.JsonProperty("data") Object rawData) {
            if (rawData instanceof Map<?, ?> m) {
                java.util.LinkedHashMap<String, Object> copy = new java.util.LinkedHashMap<>();
                m.forEach((k, v) -> copy.put(String.valueOf(k), v));
                return new JsonDataFrame(copy);
            }
            java.util.LinkedHashMap<String, Object> wrap = new java.util.LinkedHashMap<>();
            wrap.put("value", rawData);
            return new JsonDataFrame(wrap);
        }
    }
}
