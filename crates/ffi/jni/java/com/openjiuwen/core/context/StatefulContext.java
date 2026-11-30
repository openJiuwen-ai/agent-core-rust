/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context;

import java.util.Map;

/**
 * Interface for context implementations that can snapshot and restore their
 * internal state.
 *
 * <p>Mirrors the vendored {@code openjiuwen_src} {@code StatefulContext}. No
 * code in the agent-core-rust runtime checks {@code instanceof StatefulContext}
 * today; it is provided for API parity with {@code SessionModelContext}, which
 * declares {@code implements StatefulContext} so consuming code that expects
 * the contract compiles unchanged.
 */
public interface StatefulContext {

    /**
     * Snapshot the context's internal state.
     *
     * @return a serialisable state map, or {@code null} if unsupported
     */
    Map<String, Object> saveState();

    /**
     * Restore the context's internal state from a prior snapshot.
     *
     * @param state the state map produced by {@link #saveState()}
     */
    void loadState(Map<String, Object> state);
}
