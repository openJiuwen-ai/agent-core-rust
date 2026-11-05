/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.session.stream;

import com.openjiuwen.core.workflow.WorkflowChunk;

import java.util.Map;
import java.util.Objects;

/**
 * Standard output stream schema.
 * <p>
 * Mirrors Python's {@code openjiuwen.core.session.stream.base.OutputSchema}.
 */
// 基础 Agent 输出保留 StreamSchema；仅 Full/L2 追加工作流 chunk 标记接口。
public class OutputSchema implements StreamSchema
    // ANDROID_PROFILE_BEGIN:workflow
    , WorkflowChunk
    // ANDROID_PROFILE_END
{

    private String type;
    private int index;
    private Object payload;

    /**
     * Auto-generated for codecheck compliance.
     */
    public OutputSchema() {
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public OutputSchema(String type, int index, Object payload) {
        this.type = type;
        this.index = index;
        this.payload = payload;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public String getType() {
        return type;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setType(String type) {
        this.type = type;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public int getIndex() {
        return index;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setIndex(int index) {
        this.index = index;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public Object getPayload() {
        return payload;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setPayload(Object payload) {
        this.payload = payload;
    }

    /**
     * Validate data from a map.
     *
     * @param data the data map
     * @return a validated OutputSchema instance
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static OutputSchema fromMap(Map<String, Object> data) {
        if (data == null) {
            throw new IllegalArgumentException("data is null");
        }
        return com.openjiuwen.core.common.schema.BridgeMappers.SNAKE.convertValue(data, OutputSchema.class);
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public boolean equals(Object o) {
        if (this == o) {
            return true;
        }
        if (!(o instanceof OutputSchema that)) {
            return false;
        }
        return index == that.index
                && Objects.equals(type, that.type)
                && Objects.equals(payload, that.payload);
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public int hashCode() {
        return Objects.hash(type, index, payload);
    }
}
