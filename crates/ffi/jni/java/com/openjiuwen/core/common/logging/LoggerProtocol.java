/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.logging;

import java.util.Map;
import java.util.logging.Filter;
import java.util.logging.Handler;
import java.util.logging.Logger;

/**
 * Logger protocol — every logger implementation must satisfy this contract.
 * <p>
 * Java equivalent of Python's {@code LoggerProtocol}.
 * In Java we use an interface instead of a Protocol class.
 * <p>
 * 入参一律用 {@code Object[]}：{@code G.MET.04} 不允许可变数量参数，而日志调用点绝大多数只有
 * 0~4 个占位参数，因此这里为每个级别提供 0~4 元的定长默认重载，转发到唯一落点
 * {@link #log(int, String, Object[])}。超过 4 个占位参数时调用方直接传 {@code new Object[]{...}}。
 */
public interface LoggerProtocol {

    /** 日志级别：与实现侧 {@code toJulLevel} 的阈值保持一致。 */
    int LEVEL_DEBUG = 10;
    /** 日志级别：普通信息。 */
    int LEVEL_INFO = 20;
    /** 日志级别：告警。 */
    int LEVEL_WARNING = 40;
    /** 日志级别：错误。 */
    int LEVEL_ERROR = 50;

    /** 空参数常量，避免无参数调用每次都分配数组。 */
    Object[] NO_ARGS = new Object[0];

    /**
     * 统一落点：所有级别方法最终都走这里。
     *
     * @param level 级别（{@link #LEVEL_DEBUG} 等）
     * @param msg   带 {@code {}} 占位符的消息
     * @param args  占位参数，无参数时传 {@link #NO_ARGS}
     */
    void log(int level, String msg, Object[] args);

    /** 记录严重错误（实现侧可加 {@code [CRITICAL]} 前缀）。 */
    void critical(String msg, Object[] args);

    /** 记录异常堆栈。 */
    void exception(String msg, Throwable t, Object[] args);

    /** 记录 debug 级日志。 */
    default void debug(String msg) {
        log(LEVEL_DEBUG, msg, NO_ARGS);
    }

    /** 记录 debug 级日志，1 个占位参数。 */
    default void debug(String msg, Object a1) {
        log(LEVEL_DEBUG, msg, new Object[]{a1});
    }

    /** 记录 debug 级日志，2 个占位参数。 */
    default void debug(String msg, Object a1, Object a2) {
        log(LEVEL_DEBUG, msg, new Object[]{a1, a2});
    }

    /** 记录 debug 级日志，3 个占位参数。 */
    default void debug(String msg, Object a1, Object a2, Object a3) {
        log(LEVEL_DEBUG, msg, new Object[]{a1, a2, a3});
    }

    /** 记录 debug 级日志，4 个占位参数。 */
    default void debug(String msg, Object a1, Object a2, Object a3, Object a4) {
        log(LEVEL_DEBUG, msg, new Object[]{a1, a2, a3, a4});
    }

    /** 记录 info 级日志。 */
    default void info(String msg) {
        log(LEVEL_INFO, msg, NO_ARGS);
    }

    /** 记录 info 级日志，1 个占位参数。 */
    default void info(String msg, Object a1) {
        log(LEVEL_INFO, msg, new Object[]{a1});
    }

    /** 记录 info 级日志，2 个占位参数。 */
    default void info(String msg, Object a1, Object a2) {
        log(LEVEL_INFO, msg, new Object[]{a1, a2});
    }

    /** 记录 info 级日志，3 个占位参数。 */
    default void info(String msg, Object a1, Object a2, Object a3) {
        log(LEVEL_INFO, msg, new Object[]{a1, a2, a3});
    }

    /** 记录 info 级日志，4 个占位参数。 */
    default void info(String msg, Object a1, Object a2, Object a3, Object a4) {
        log(LEVEL_INFO, msg, new Object[]{a1, a2, a3, a4});
    }

    /** 记录 warning 级日志。 */
    default void warning(String msg) {
        log(LEVEL_WARNING, msg, NO_ARGS);
    }

    /** 记录 warning 级日志，1 个占位参数。 */
    default void warning(String msg, Object a1) {
        log(LEVEL_WARNING, msg, new Object[]{a1});
    }

    /** 记录 warning 级日志，2 个占位参数。 */
    default void warning(String msg, Object a1, Object a2) {
        log(LEVEL_WARNING, msg, new Object[]{a1, a2});
    }

    /** 记录 warning 级日志，3 个占位参数。 */
    default void warning(String msg, Object a1, Object a2, Object a3) {
        log(LEVEL_WARNING, msg, new Object[]{a1, a2, a3});
    }

    /** 记录 warning 级日志，4 个占位参数。 */
    default void warning(String msg, Object a1, Object a2, Object a3, Object a4) {
        log(LEVEL_WARNING, msg, new Object[]{a1, a2, a3, a4});
    }

    /** 记录 warn 级日志。 */
    default void warn(String msg) {
        log(LEVEL_WARNING, msg, NO_ARGS);
    }

    /** 记录 warn 级日志，1 个占位参数。 */
    default void warn(String msg, Object a1) {
        log(LEVEL_WARNING, msg, new Object[]{a1});
    }

    /** 记录 warn 级日志，2 个占位参数。 */
    default void warn(String msg, Object a1, Object a2) {
        log(LEVEL_WARNING, msg, new Object[]{a1, a2});
    }

    /** 记录 warn 级日志，3 个占位参数。 */
    default void warn(String msg, Object a1, Object a2, Object a3) {
        log(LEVEL_WARNING, msg, new Object[]{a1, a2, a3});
    }

    /** 记录 warn 级日志，4 个占位参数。 */
    default void warn(String msg, Object a1, Object a2, Object a3, Object a4) {
        log(LEVEL_WARNING, msg, new Object[]{a1, a2, a3, a4});
    }

    /** 记录 error 级日志。 */
    default void error(String msg) {
        log(LEVEL_ERROR, msg, NO_ARGS);
    }

    /** 记录 error 级日志，1 个占位参数。 */
    default void error(String msg, Object a1) {
        log(LEVEL_ERROR, msg, new Object[]{a1});
    }

    /** 记录 error 级日志，2 个占位参数。 */
    default void error(String msg, Object a1, Object a2) {
        log(LEVEL_ERROR, msg, new Object[]{a1, a2});
    }

    /** 记录 error 级日志，3 个占位参数。 */
    default void error(String msg, Object a1, Object a2, Object a3) {
        log(LEVEL_ERROR, msg, new Object[]{a1, a2, a3});
    }

    /** 记录 error 级日志，4 个占位参数。 */
    default void error(String msg, Object a1, Object a2, Object a3, Object a4) {
        log(LEVEL_ERROR, msg, new Object[]{a1, a2, a3, a4});
    }

    /** 记录严重错误（单个参数）。 */
    default void critical(String msg) {
        critical(msg, NO_ARGS);
    }

    /** 记录严重错误，1 个占位参数。 */
    default void critical(String msg, Object a1) {
        critical(msg, new Object[]{a1});
    }

    /** 记录严重错误，2 个占位参数。 */
    default void critical(String msg, Object a1, Object a2) {
        critical(msg, new Object[]{a1, a2});
    }

    /** 记录严重错误，3 个占位参数。 */
    default void critical(String msg, Object a1, Object a2, Object a3) {
        critical(msg, new Object[]{a1, a2, a3});
    }

    /** 记录严重错误，4 个占位参数。 */
    default void critical(String msg, Object a1, Object a2, Object a3, Object a4) {
        critical(msg, new Object[]{a1, a2, a3, a4});
    }

    /** 记录异常堆栈（无占位参数）。 */
    default void exception(String msg, Throwable t) {
        exception(msg, t, NO_ARGS);
    }

    /** 记录异常堆栈，1 个占位参数。 */
    default void exception(String msg, Throwable t, Object a1) {
        exception(msg, t, new Object[]{a1});
    }

    /** 记录异常堆栈，2 个占位参数。 */
    default void exception(String msg, Throwable t, Object a1, Object a2) {
        exception(msg, t, new Object[]{a1, a2});
    }

    /** 记录异常堆栈，3 个占位参数。 */
    default void exception(String msg, Throwable t, Object a1, Object a2, Object a3) {
        exception(msg, t, new Object[]{a1, a2, a3});
    }

    /** 记录异常堆栈，4 个占位参数。 */
    default void exception(String msg, Throwable t, Object a1, Object a2, Object a3, Object a4) {
        exception(msg, t, new Object[]{a1, a2, a3, a4});
    }

    // ==================== 兼容旧实现的变长参数默认方法（已废弃） ====================
    // 旧版 LoggerProtocol 的全部级别方法都是 Object... 变长参数。外部若有自己的实现类，
    // 在本次改造后会出现「未覆盖 log(int,String,Object[])」的编译错误。下面这组默认方法让
    // 旧实现继续可用：新的抽象落点反向委托回旧的变长参数实现。
    // 业务代码请勿再调用（G.MET.04 禁止可变数量参数），实现类请覆盖数组版本。

    /** 已废弃：请实现 {@link #log(int, String, Object[])}。 */
    @Deprecated(since = "2026", forRemoval = true)
    default void debug(String msg, Object... args) {
        log(LEVEL_DEBUG, msg, args);
    }

    /** 已废弃：请实现 {@link #log(int, String, Object[])}。 */
    @Deprecated(since = "2026", forRemoval = true)
    default void info(String msg, Object... args) {
        log(LEVEL_INFO, msg, args);
    }

    /** 已废弃：请实现 {@link #log(int, String, Object[])}。 */
    @Deprecated(since = "2026", forRemoval = true)
    default void warning(String msg, Object... args) {
        log(LEVEL_WARNING, msg, args);
    }

    /** 已废弃：请实现 {@link #log(int, String, Object[])}。 */
    @Deprecated(since = "2026", forRemoval = true)
    default void error(String msg, Object... args) {
        log(LEVEL_ERROR, msg, args);
    }

    /** 设置日志级别。 */
    void setLevel(int level);

    /** Add a log handler. */
    default void addHandler(Handler handler) {
        // Default no-op — override in implementations backed by java.util.logging.
    }

    /** Remove a log handler. */
    default void removeHandler(Handler handler) {
        // Default no-op — override in implementations backed by java.util.logging.
    }

    /** Add a log filter. */
    default void addFilter(Filter filter) {
        // Default no-op — override in implementations backed by java.util.logging.
    }

    /** Remove a log filter. */
    default void removeFilter(Filter filter) {
        // Default no-op — override in implementations backed by java.util.logging.
    }

    /** Return the inner logger object. */
    default Logger logger() {
        throw new IllegalStateException("logger() returned no value");
    }

    /** Get logger configuration. */
    Map<String, Object> getConfig();

    /** Reconfigure logger with new config. */
    void reconfigure(Map<String, Object> config);
}

