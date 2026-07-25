/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.ua;

/**
 * No-op listener used when UA atomicity is disabled or gate is not wired yet.
 */
public final class NoOpUaCommitListener implements UaCommitListener {

    @Override
    public void onUaPairCommitted(String sessionId, int uaTurnSeq) {
        // intentionally empty
    }
}
