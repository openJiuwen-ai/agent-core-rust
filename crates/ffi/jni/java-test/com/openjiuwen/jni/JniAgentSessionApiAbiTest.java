/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import org.junit.jupiter.api.Test;

import java.lang.reflect.Method;

import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * Regression tests for the barge-mirror JNI signatures registered by
 * {@code jni_barge_mirror.rs}.
 */
class JniAgentSessionApiAbiTest {

    @Test
    void bargeMirrorNativeSignaturesMatchRust() throws Exception {
        Class<?> api = Class.forName("com.openjiuwen.jni.JniAgentSessionApi", false,
                getClass().getClassLoader());

        Method upsert = api.getMethod("nativeUpsertPending", String.class, String.class,
                String.class, String.class, String.class, String.class, String.class,
                boolean.class);
        assertEquals(void.class, upsert.getReturnType());

        Method park = api.getMethod("nativeParkGatedTool", String.class, String.class,
                String.class, String.class, String.class, String.class);
        assertEquals(void.class, park.getReturnType());

        Method register = api.getMethod("nativeRegisterLiveOpenForTests", String.class,
                String.class, String.class, String.class, String.class, int.class);
        assertEquals(void.class, register.getReturnType());
    }
}
