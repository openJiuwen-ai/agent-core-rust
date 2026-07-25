/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import org.a2aproject.sdk.server.events.MainEventBusProcessor;

import java.lang.reflect.Method;

/**
 * Starts and stops {@link MainEventBusProcessor} outside CDI (package-private lifecycle methods).
 */
final class MainEventBusProcessorSupport {

    private MainEventBusProcessorSupport() {
    }

    static void start(MainEventBusProcessor processor) {
        invokeLifecycle(processor, "start");
    }

    static void stop(MainEventBusProcessor processor) {
        invokeLifecycle(processor, "stop");
    }

    private static void invokeLifecycle(MainEventBusProcessor processor, String methodName) {
        try {
            Method method = MainEventBusProcessor.class.getDeclaredMethod(methodName);
            method.setAccessible(true);
            method.invoke(processor);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Failed to " + methodName + " MainEventBusProcessor", e);
        }
    }
}
