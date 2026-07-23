/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.llm;

/**
 * Thread-scoped id for one chat-model invocation so framework
 * {@code Before request chat model} logs can share the same {@code model_call_id}
 * as {@code [LLM-INPUT]} / {@code [LLM-OUTPUT]}.
 *
 * <p>Sunk to Rust (step 1.1d): the ThreadLocal state lives in the Rust
 * {@code model_call_id} module (thread_local!); this class is a thin native
 * shell. JNI native methods execute on the calling Java thread, so the rust
 * thread_local and the former java ThreadLocal occupy the same thread.
 */
public final class ModelCallIdContext {

    static {
        com.openjiuwen.jni.NativeLibLoader.load();
    }

    private ModelCallIdContext() {
    }

    public static void set(String modelCallId) {
        // Rust `model_call_id::set` trims and treats a blank id as "clear",
        // matching the former java ThreadLocal remove-on-blank behavior.
        nativeSetModelCallId(modelCallId == null ? "" : modelCallId);
    }

    public static String get() {
        return nativeGetModelCallId();
    }

    public static void clear() {
        nativeClearModelCallId();
    }

    private static native void nativeSetModelCallId(String modelCallId);

    private static native String nativeGetModelCallId();

    private static native void nativeClearModelCallId();
}
