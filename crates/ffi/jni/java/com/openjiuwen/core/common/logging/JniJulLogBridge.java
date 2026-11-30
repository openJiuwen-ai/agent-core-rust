/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.logging;

import java.util.Locale;
import java.util.logging.Level;
import java.util.logging.Logger;

/**
 * Thin Rust→JUL bridge so first-class markers emitted from the native core
 * ({@code [LLM-OUTPUT]}, {@code [CHECKPOINT-COMMIT]}, …) land in the same
 * {@code run*.log} as Java {@link DefaultLogger} output.
 *
 * <p>Called from {@code jni_jul_log} on every filtered {@code log::} record.
 * Logger names match {@link DefaultLogger} ({@code openjiuwen.&lt;type&gt;}).
 */
public final class JniJulLogBridge {

    private JniJulLogBridge() {
    }

    /**
     * Forward one native log line into JUL.
     *
     * @param target  JUL logger name (e.g. {@code openjiuwen.llm}); blank → {@code openjiuwen.common}
     * @param level   {@code INFO}/{@code WARN}/{@code ERROR}/{@code DEBUG} (case-insensitive)
     * @param message already-formatted message body (includes tags like {@code [LLM-OUTPUT]})
     */
    public static void log(String target, String level, String message) {
        if (message == null || message.isEmpty()) {
            return;
        }
        String name = (target == null || target.isBlank()) ? "openjiuwen.common" : target;
        Logger.getLogger(name).log(toJulLevel(level), message);
    }

    private static Level toJulLevel(String level) {
        if (level == null) {
            return Level.INFO;
        }
        switch (level.trim().toUpperCase(Locale.ROOT)) {
            case "ERROR":
            case "SEVERE":
            case "CRITICAL":
                return Level.SEVERE;
            case "WARN":
            case "WARNING":
                return Level.WARNING;
            case "DEBUG":
            case "FINE":
            case "TRACE":
                return Level.FINE;
            default:
                return Level.INFO;
        }
    }
}
