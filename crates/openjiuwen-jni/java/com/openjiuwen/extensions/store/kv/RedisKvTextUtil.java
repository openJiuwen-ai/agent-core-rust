/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.store.kv;

import java.nio.charset.StandardCharsets;

/**
 * Text helpers for {@link com.openjiuwen.extensions.store.kv.RedisStore} values
 * (provided by openjiuwen_src).
 */
public final class RedisKvTextUtil {

    private RedisKvTextUtil() {
    }

    /**
     * Decode a Redis entry stored as UTF-8 text (for example JSON A2A task payloads).
     */
    public static String decodeUtf8Text(Object raw) {
        if (raw == null) {
            return null;
        }
        if (raw instanceof byte[] bytes) {
            return new String(bytes, StandardCharsets.UTF_8);
        }
        if (raw instanceof CharSequence sequence) {
            return sequence.toString();
        }
        return String.valueOf(raw);
    }
}
