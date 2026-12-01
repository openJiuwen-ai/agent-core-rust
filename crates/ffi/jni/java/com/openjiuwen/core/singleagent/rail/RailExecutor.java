/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.rail;

import com.openjiuwen.core.common.exception.ExceptionBoundary;

import java.util.Optional;

/**
 * Utility class that replaces the Python {@code @rail} decorator.
 *
 * <p>Fires lifecycle events (before/after/on_exception) around a method body,
 * with optional retry support via {@link RetryRequest}.</p>
 *
 * <p>Usage:
 * <pre>{@code
 * return RailExecutor.execute(ctx, before, after, onException, () -> {
 *     // method body
 *     return result;
 * });
 * }</pre>
 *
 * @since 0.1.7
 */
public final class RailExecutor {

    private RailExecutor() {
    }

    /**
     * Execute a callable with rail lifecycle events.
     *
     * @param ctx         the callback context
     * @param before      event fired before execution (may be null)
     * @param after       event fired after execution in finally block (may be null)
     * @param onException event fired when exception occurs (may be null)
     * @param body        the callable to execute
     * @param <T>         return type
     * @return the result from body, or {@link Optional#empty()} when execution is skipped
     */
    public static <T> Optional<T> execute(
            AgentCallbackContext ctx,
            AgentCallbackEvent before,
            AgentCallbackEvent after,
            AgentCallbackEvent onException,
            RailBody<T> body
    ) {
        int attempt = 0;
        while (true) {
            ctx.consumeRetryRequest();
            ctx.setRetryAttempt(attempt);
            ctx.setException(null);
            try {
                // 用布尔标记表示「执行体失败」，避免把 Optional 本身置为 null。
                boolean[] failed = {false};
                Optional<T> outcome = ExceptionBoundary.recover("rail.execute",
                        t -> onRailBodyFailure(ctx, onException, t, failed),
                        () -> runRailBody(ctx, before, body));
                if (!failed[0]) {
                    return outcome;
                }
                applyRetry(ctx);
                attempt++;
            } finally {
                fireAfterEvent(ctx, after);
            }
        }
    }

    /**
     * 处理 rail 执行体抛出的异常：记录异常、触发 on_exception 事件并标记本次执行失败。
     *
     * @param ctx         回调上下文
     * @param onException 异常事件（可能为 null）
     * @param throwable   执行体抛出的异常
     * @param failed      失败标记数组，方法内会把首元素置为 true
     * @param <T>         返回类型
     * @return 始终为空的 {@link Optional}
     */
    private static <T> Optional<T> onRailBodyFailure(AgentCallbackContext ctx,
                                                     AgentCallbackEvent onException,
                                                     Throwable throwable,
                                                     boolean[] failed) {
        ctx.setException(unwrapException(throwable));
        if (onException != null) {
            ctx.fire(onException);
        }
        failed[0] = true;
        return Optional.empty();
    }

    /**
     * 把任意异常规整成 {@link Exception}：运行时异常与受检异常原样返回，其余包装成
     * {@link IllegalStateException}。
     *
     * @param throwable 待规整的异常
     * @return 规整后的异常
     */
    private static Exception unwrapException(Throwable throwable) {
        if (throwable instanceof Exception exception) {
            return exception;
        }
        return new IllegalStateException(throwable);
    }

    /**
     * 执行 rail 主体：先触发 before 事件，若上下文要求强制结束则跳过执行体。
     *
     * @param ctx    回调上下文
     * @param before before 事件（可能为 null）
     * @param body   执行体
     * @param <T>    返回类型
     * @return 执行体结果；强制结束时为空 {@link Optional}
     * @throws Exception 执行体抛出的受检异常，由调用边界统一处理
     */
    private static <T> Optional<T> runRailBody(AgentCallbackContext ctx,
                                               AgentCallbackEvent before,
                                               RailBody<T> body) throws Exception {
        if (before != null) {
            ctx.fire(before);
        }
        if (ctx.hasForceFinishRequest()) {
            return Optional.empty();
        }
        return Optional.ofNullable(body.execute());
    }

    /**
     * 失败后按重试请求决定继续重试还是直接抛出失败；有延迟时先等待。
     *
     * @param ctx 回调上下文（提供失败原因与重试请求）
     */
    private static void applyRetry(AgentCallbackContext ctx) {
        Exception failure = ctx.getException();
        RetryRequest retryRequest = ctx.consumeRetryRequest();
        if (retryRequest == null) {
            throwFailure(failure);
        } else if (retryRequest.getDelaySeconds() > 0) {
            sleepBeforeRetry(retryRequest.getDelaySeconds());
        }
    }

    /**
     * 触发 after 事件。
     *
     * @param ctx   回调上下文
     * @param after after 事件（可能为 null）
     */
    private static void fireAfterEvent(AgentCallbackContext ctx, AgentCallbackEvent after) {
        if (after != null) {
            ctx.fire(after);
        }
    }

    /**
     * 没有重试请求时把失败抛出去：运行时异常原样抛，其余包装成领域错误。
     *
     * @param failure 失败原因
     */
    private static void throwFailure(Exception failure) {
        if (failure instanceof RuntimeException re) {
            throw re;
        }
        throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(
                com.openjiuwen.core.common.exception.StatusCode.ERROR,
                String.valueOf(failure), null, failure, java.util.Map.of());
    }

    /**
     * 重试前等待，被中断时恢复中断标志并抛出领域错误。
     *
     * @param delaySeconds 等待秒数
     */
    private static void sleepBeforeRetry(double delaySeconds) {
        try {
            Thread.sleep((long) (delaySeconds * 1000));
        } catch (InterruptedException ie) {
            Thread.currentThread().interrupt();
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(
                    com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "Rail retry interrupted", null, ie, java.util.Map.of());
        }
    }

    /**
     * Functional interface for the body of a railed method.
     *
     * @param <T> return type
     */
    @FunctionalInterface
    public interface RailBody<T extends Object> {
        T execute() throws Exception;
    }
}
