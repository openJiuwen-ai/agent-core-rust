/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm;

/**
 * Thread-scoped id for one chat-model invocation so framework
 * {@code Before request chat model} logs can share the same {@code model_call_id}
 * as {@code [LLM-INPUT]} / {@code [LLM-OUTPUT]}.
 *
 * <p>Lives in openjiuwen_extension (not openjiuwen_src) so core stays clean.
 */
public final class ModelCallIdContext {

    private static final ThreadLocal<String> CURRENT = new ThreadLocal<>();

    private ModelCallIdContext() {
    }

    public static void set(String modelCallId) {
        if (modelCallId == null || modelCallId.isBlank()) {
            CURRENT.remove();
            return;
        }
        CURRENT.set(modelCallId.trim());
    }

    public static String get() {
        String id = CURRENT.get();
        return id != null ? id : "";
    }

    public static void clear() {
        CURRENT.remove();
    }
}
