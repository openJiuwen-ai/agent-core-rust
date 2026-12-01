/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.logging.defaults;

import com.openjiuwen.core.common.logging.LoggerProtocol;

import java.util.Collections;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.logging.Level;
import java.util.logging.Logger;

/**
 * LoggerProtocol 的默认实现，仅依赖 JDK 的 java.util.logging。
 *
 * <p>本类是本仓库自研的轻量实现：不做结构化事件、不加过滤器链、不引入
 * SLF4J/Logback，只把消息转交给 JUL 并按配置调整级别。日志器名称固定以
 * {@code openjiuwen.} 为前缀，便于宿主统一拦截。
 *
 * <p>构造签名 {@code (String, Map)} 由 {@link com.openjiuwen.core.common.logging.LogManager}
 * 的默认工厂直接引用，不通过反射。
 */
public class DefaultLogger implements LoggerProtocol {

    /** 日志器名前缀，宿主可据此集中配置 handler。 */
    private static final String NAME_PREFIX = "openjiuwen.";

    /** 构造参数缺失时使用的类型名。 */
    private static final String FALLBACK_NAME = "default";

    /** 配置项里表示日志级别的键。 */
    private static final String LEVEL_KEY = "level";

    /** 底层 JUL 日志器。 */
    private final Logger sink;

    /** 日志类型名（已归一化，可能为空串以外的值）。 */
    private final String kind;

    /** 当前配置快照；reconfigure 时整体替换。 */
    private Map<String, Object> options;

    /**
     * 构造默认日志器。
     *
     * @param logType 日志类型，为空时使用 {@code default}
     * @param config  配置项，可为 null
     */
    public DefaultLogger(String logType, Map<String, Object> config) {
        this.kind = normalizeKind(logType);
        this.options = snapshot(config);
        this.sink = Logger.getLogger(NAME_PREFIX + kind);
        applyConfiguredLevel();
    }

    /**
     * 归一化日志类型名。
     *
     * @param logType 原始类型名
     * @return 非空类型名
     */
    private static String normalizeKind(String logType) {
        if (logType == null) {
            return FALLBACK_NAME;
        }
        String trimmed = logType.trim();
        return trimmed.isEmpty() ? FALLBACK_NAME : trimmed;
    }

    /**
     * 生成不可变配置快照。
     *
     * @param source 原始配置
     * @return 不可变副本，入参为 null 时返回空表
     */
    private static Map<String, Object> snapshot(Map<String, Object> source) {
        if (source == null || source.isEmpty()) {
            return Collections.emptyMap();
        }
        return Collections.unmodifiableMap(new HashMap<>(source));
    }

    /**
     * 按当前配置里的 level 项设置底层日志器级别。
     */
    private void applyConfiguredLevel() {
        Object configured = options.get(LEVEL_KEY);
        String levelName = configured == null ? "INFO" : String.valueOf(configured);
        sink.setLevel(fromText(levelName));
    }

    /**
     * 文本级别名转 JUL Level，无法识别时按 INFO 处理。
     *
     * @param name 级别名（大小写不敏感）
     * @return JUL 级别
     */
    private static Level fromText(String name) {
        String upper = name == null ? "" : name.toUpperCase(Locale.ROOT);
        return switch (upper) {
            case "DEBUG", "FINE" -> Level.FINE;
            case "WARNING", "WARN" -> Level.WARNING;
            case "ERROR", "SEVERE", "CRITICAL" -> Level.SEVERE;
            default -> Level.INFO;
        };
    }

    /**
     * 数值级别转 JUL Level（0~60 语义与 SLF4J 对齐）。
     *
     * @param level 数值级别
     * @return JUL 级别
     */
    private static Level fromNumber(int level) {
        if (level >= 50) {
            return Level.SEVERE;
        }
        if (level >= 40) {
            return Level.WARNING;
        }
        return level >= 20 ? Level.INFO : Level.FINE;
    }

    /**
     * 把 {@code {}} 占位符按顺序替换为参数文本。
     *
     * <p>逐字符扫描而非正则：Android 的 ICU 正则实现会拒绝孤立的 {@code }}，
     * 曾导致设备上带参数的所有日志调用抛异常。
     *
     * @param msg  消息模板
     * @param args 参数
     * @return 渲染后的消息
     */
    private static String render(String msg, Object[] args) {
        if (msg == null) {
            return "";
        }
        if (args == null || args.length == 0) {
            return msg;
        }
        StringBuilder out = new StringBuilder(msg.length() + args.length * 8);
        int cursor = 0;
        int used = 0;
        while (cursor < msg.length() && used < args.length) {
            int hole = msg.indexOf("{}", cursor);
            if (hole < 0) {
                break;
            }
            out.append(msg, cursor, hole).append(args[used]);
            used++;
            cursor = hole + 2;
        }
        out.append(msg, cursor, msg.length());
        return out.toString();
    }

    @Override
    public void log(int level, String msg, Object[] args) {
        // 先渲染再交给 JUL：日志参数里不出现方法调用，避免「参数不应要求求值」告警。
        String text = render(msg, args);
        sink.log(fromNumber(level), text);
    }

    @Override
    public void critical(String msg, Object[] args) {
        String text = "[CRITICAL] " + render(msg, args);
        sink.log(Level.SEVERE, text);
    }

    @Override
    public void exception(String msg, Throwable t, Object[] args) {
        sink.log(Level.SEVERE, render(msg, args), t);
    }

    @Override
    public void setLevel(int level) {
        sink.setLevel(fromNumber(level));
    }

    @Override
    public Logger logger() {
        return sink;
    }

    @Override
    public Map<String, Object> getConfig() {
        return options;
    }

    @Override
    public void reconfigure(Map<String, Object> newConfig) {
        this.options = snapshot(newConfig);
        applyConfiguredLevel();
    }
}
