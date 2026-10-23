/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.rail;

/**
 * Optional native lifecycle binding for rails installed on a native-backed agent.
 *
 * <p>The agent supplies only its opaque instance identifier. The rail owns its native
 * attachment details. The owner may call {@link #detach(String)} when attach
 * fails because native attachment may have completed before an error surfaced.
 * Detach must be safe for stale or repeated bindings.</p>
 */
public interface NativeRailBinding {
    void attach(String agentInstanceId);

    void detach(String agentInstanceId);
}
