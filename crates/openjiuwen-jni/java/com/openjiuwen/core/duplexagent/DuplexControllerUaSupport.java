/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.controller.ControllerAccess;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.react.ReactLoop;

/**
 * Thin-shell UA support leftovers. RoutingEventHandler wiring removed.
 */
public final class DuplexControllerUaSupport {

    private DuplexControllerUaSupport() {
    }

    public static void wireCheckpointPersist(ControllerConfig config) {
        // no-op: SessionModelContext UA persist flag lives on rust path
    }

    public static void wireUaAtomicity(DuplexController controller, ReactLoop reactLoop) {
        if (controller == null || reactLoop == null) {
            return;
        }
        ControllerConfig config = ControllerAccess.config(controller);
        reactLoop.configureUaAtomicity(
                com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport
                        .isSessionUaAtomicityEnabled(config),
                controller.getUaCommitListener());
    }
}
