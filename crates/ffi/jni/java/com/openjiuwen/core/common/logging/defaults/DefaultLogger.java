/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.logging.defaults;

import com.openjiuwen.core.common.logging.LoggerProtocol;

import java.util.Map;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.Locale;

/**
 * Default logger implementation backed by {@link java.util.logging} (JDK only).
 * <p>
 * Mirrors agent-core-java's {@code DefaultLogger} contract: a public constructor
 * {@code (String logType, Map<String, Object> config)} and the {@link LoggerProtocol}
 * surface, so it can be reflectively loaded by {@link com.openjiuwen.core.common.logging.LogManager}
 * when no explicit {@code LoggerFactory} is set.
 * <p>
 * The original is SLF4J/Logback-backed with structured event logging (MDC, JSON
 * events, control-char sanitization). This implementation keeps the dependency
 * surface small (JDK only) while preserving the protocol; records are forwarded
 * to a {@code java.util.logging.Logger} named {@code openjiuwen.<logType>} and
 * propagate to the root handlers (console by default). This is a thin logging
 * utility, not core agent behavior, so it stays in Java (core rule: Rust
 * implements behavior, Java is a thin delegation glue layer).
 */
public class DefaultLogger implements LoggerProtocol {

    private final String logType;
    private Map<String, Object> config;
    private final Logger jul;

    public DefaultLogger(String logType, Map<String, Object> config) {
        this.logType = logType != null ? logType : "default";
        this.config = config != null ? Map.copyOf(config) : Map.of();
        this.jul = Logger.getLogger("openjiuwen." + this.logType);
        applyLevel();
    }

    private void applyLevel() {
        Object lvl = config != null ? config.get("level") : null;
        this.jul.setLevel(toJulLevel(lvl != null ? String.valueOf(lvl) : "INFO"));
    }

    private static Level toJulLevel(String name) {
        if (name == null) {
            return Level.INFO;
        }
        return switch (name.toUpperCase(Locale.ROOT)) {
            case "DEBUG", "FINE" -> Level.FINE;
            case "WARNING", "WARN" -> Level.WARNING;
            case "ERROR", "SEVERE", "CRITICAL" -> Level.SEVERE;
            default -> Level.INFO;
        };
    }

    private static Level toJulLevel(int level) {
        Level mapped;
        if (level >= 50) {
            mapped = Level.SEVERE;
        } else if (level >= 40) {
            mapped = Level.WARNING;
        } else if (level >= 20) {
            mapped = Level.INFO;
        } else {
            mapped = Level.FINE;
        }
        return mapped;
    }

    private static String format(String msg, Object[] args) {
        if (msg == null) {
            return "";
        }
        if (args == null || args.length == 0) {
            return msg;
        }
        String formatted = msg;
        for (Object arg : args) {
            // Literal substitution of the first "{}" — deliberately not a regex.
            // The previous `replaceFirst("\\{}", ...)` is legal on a desktop
            // OpenJDK, where a lone '}' is an ordinary character, but Android's
            // ICU-backed java.util.regex rejects it ("PatternSyntaxException:
            // Syntax error in regexp pattern near index 3"), so on-device every
            // argument-bearing log call threw while an agent was being built.
            // Same semantics, same one-placeholder-per-argument ordering.
            int at = formatted.indexOf("{}");
            if (at < 0) {
                break;
            }
            formatted = formatted.substring(0, at)
                    + String.valueOf(arg)
                    + formatted.substring(at + 2);
        }
        return formatted;
    }

    @Override
    public void log(int level, String msg, Object[] args) {
        // 先把消息渲染到局部变量：日志参数里不放方法调用，避免「参数不应要求求值」规则告警。
        String rendered = format(msg, args);
        jul.log(toJulLevel(level), rendered);
    }

    @Override
    public void critical(String msg, Object[] args) {
        String rendered = "[CRITICAL] " + format(msg, args);
        jul.log(Level.SEVERE, rendered);
    }

    @Override
    public void exception(String msg, Throwable t, Object[] args) {
        jul.log(Level.SEVERE, format(msg, args), t);
    }

    @Override
    public void setLevel(int level) {
        jul.setLevel(toJulLevel(level));
    }

    @Override
    public Logger logger() {
        return jul;
    }

    @Override
    public Map<String, Object> getConfig() {
        return config;
    }

    @Override
    public void reconfigure(Map<String, Object> newConfig) {
        this.config = newConfig != null ? Map.copyOf(newConfig) : Map.of();
        applyLevel();
    }
}
