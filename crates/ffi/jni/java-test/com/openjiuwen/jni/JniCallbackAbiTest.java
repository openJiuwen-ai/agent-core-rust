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
    void duplexTurnAndModelSignaturesMatchNativeRegistration() throws Exception {
        Class<?> agent = Class.forName("com.openjiuwen.jni.JniDuplexReActAgent", false, getClass().getClassLoader());
        assertEquals(String.class, agent.getMethod("invoke", String.class, String.class).getReturnType());
        assertEquals(String.class, agent.getMethod("addTool", String.class).getReturnType());
        assertEquals(void.class, agent.getMethod("configureWindow",
                long.class, long.class, boolean.class).getReturnType());
        Class<?> session = Class.forName("com.openjiuwen.jni.JniSession", false, getClass().getClassLoader());
        assertEquals(String.class, session.getDeclaredMethod("bindNative", long.class, String.class,
                String.class, byte[].class, String.class, java.util.function.Function.class,
                JniSession.Port.class).getReturnType());
        assertEquals(long.class, session.getDeclaredMethod("evaluateNative", long.class,
                String.class, java.util.concurrent.CompletableFuture.class).getReturnType());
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
