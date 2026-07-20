/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.ua;

import com.openjiuwen.core.controller.CockpitControllerConfigSupport;
import com.openjiuwen.core.controller.ControllerConfig;

/**
 * Bridges U+A commits to {@link SessionUaGate#markFirstA(String, int)} when UA atomicity is enabled.
 */
public final class UaGateListener implements UaCommitListener {

    private final SessionUaGate gate;
    private final ControllerConfig config;

    public UaGateListener(SessionUaGate gate, ControllerConfig config) {
        this.gate = gate;
        this.config = config;
    }

    @Override
    public void onUaPairCommitted(String sessionId, int uaTurnSeq) {
        if (CockpitControllerConfigSupport.isSessionUaAtomicityEnabled(config)) {
            gate.markFirstA(sessionId, uaTurnSeq);
        }
    }
}
