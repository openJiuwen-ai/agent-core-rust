/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

/**
 * Whether {@link ReactLoop} writes messages into the shared session {@link com.openjiuwen.core.context.ModelContext}.
 */
public enum ContextCommitPolicy {

    /** Formal react task: stamp and persist to the shared buffer. */
    LOOP,

    /** Matcher∥LLM warmup: model call only, no buffer writes. */
    SPECULATIVE;

    public boolean shouldPersist() {
        return this == LOOP;
    }
}
