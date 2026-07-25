/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.extensions.a2a.common.A2aConstants;

/**
 * Constants for openJiuwen A2A server.
 */
public final class A2aServerConstants {

    public static final String JSON_RPC_PATH = A2aConstants.JSON_RPC_PATH;

    private A2aServerConstants() {
    }

    public static final class ContextKeys {
        public static final String IS_STREAM_KEY = "isStream";

        private ContextKeys() {
        }
    }
}
