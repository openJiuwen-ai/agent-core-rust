/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.ControllerConfig;

/** 会话引擎在用户输入和首个助手回复之间保留原子边界。 */
public final class DuplexControllerConfig extends ControllerConfig {
    public boolean isEnableSessionUaAtomicity() {
        return true;
    }
}
