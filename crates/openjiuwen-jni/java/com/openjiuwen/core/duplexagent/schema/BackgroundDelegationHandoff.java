/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import java.util.Map;

/**
 * Shared markers for background-delegation handoff force-finish (host React exits without
 * settling A2A; deferred settle waits for U*d).
 */
public final class BackgroundDelegationHandoff {

    public static final String RESULT_TYPE = "background_delegation_handoff";

    private BackgroundDelegationHandoff() {
    }

    public static Map<String, Object> forceFinishResult() {
        return Map.of("result_type", RESULT_TYPE);
    }
}
