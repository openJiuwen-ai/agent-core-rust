/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.ua;

/**
 * Callback after a User+Assistant pair is committed to the shared session buffer.
 */
public interface UaCommitListener {

    void onUaPairCommitted(String sessionId, int uaTurnSeq);
}
