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
        Class<?> turns = Class.forName("com.openjiuwen.jni.JniDuplexTurnRuntime", false, getClass().getClassLoader());
        assertEquals(String.class, turns.getMethod("nativeStartAgentTurn",
                String.class, String.class, String.class, String.class).getReturnType());
        assertEquals(boolean.class, turns.getMethod("nativeCancelTurn", String.class).getReturnType());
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
