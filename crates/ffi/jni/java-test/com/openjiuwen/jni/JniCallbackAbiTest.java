/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import org.junit.jupiter.api.Test;

import java.lang.reflect.Method;

import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * Regression tests for the JNI callback ABI methods invoked from Rust.
 */
class JniCallbackAbiTest {

    @Test
    void duplexDispatchCallbackObjectOverloadExists() throws Exception {
        Class<?> type = Class.forName(
                "com.openjiuwen.jni.JniDuplexReActAgent", false, getClass().getClassLoader());
        Method method = type.getMethod("dispatchCallback", Object.class, String.class,
                String.class, Object.class, String.class, String.class, String.class, String.class);
        assertEquals(String.class, method.getReturnType());
    }

    @Test
    void singleAgentDispatchCallbackWithWritebackObjectOverloadExists() throws Exception {
        Class<?> type = Class.forName(
                "com.openjiuwen.jni.JniReActAgent", false, getClass().getClassLoader());
        Method method = type.getMethod("dispatchCallbackWithWriteback", Object.class,
                String.class, String.class, String.class, String.class, String.class);
        assertEquals(String.class, method.getReturnType());
    }
}
