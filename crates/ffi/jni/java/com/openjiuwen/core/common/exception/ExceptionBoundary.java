package com.openjiuwen.core.common.exception;

import com.openjiuwen.core.common.logging.Loggers;

import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;
import java.util.function.Function;

/**
 * 受检异常的统一边界。
 *
 * <p>仓库里有少量既有接口沿用了 {@code throws Exception} 签名（{@code Tool#invoke}、
 * {@code Model#invoke}、{@code Model#stream}、{@code BaseOutputParser#parse}、
 * {@code RailBody#execute} 等）。改动这些签名会波及下游 SDK 与 JNI ABI，因此调用方只能在
 * 每个调用点写 {@code catch (Exception)}，既捕获过宽又散落各文件。
 *
 * <p>这里把「受检异常如何离开调用点」这一件事收敛到唯一一处：调用方只声明自己的意图，
 * 不再直接捕获异常基类。
 *
 * <ul>
 *   <li>{@link #call(String, Body)}：受检异常统一转成 {@link IllegalStateException}，
 *       运行时异常原样向上抛（保持调用方既有语义）。</li>
 *   <li>{@link #recover(String, Function, Body)}：任意异常交给调用方给出的兜底函数，
 *       用于「失败要返回默认值 / 要按领域错误类型重新抛出」的场景。</li>
 *   <li>{@link #attempt(String, Body)}：收集失败原因而不向上抛，用于 destroy/unregister
 *       这类「失败不能中断后续清理」的场景。</li>
 * </ul>
 *
 * <p>本类是全仓唯一的 {@code catch (Throwable)} 边界，新增调用点请复用这里，不要再在
 * 业务代码里直接捕获异常基类。
 */
public final class ExceptionBoundary {

    /** 可能抛出受检异常的计算体。 */
    @FunctionalInterface
    public interface Body<T> {
        /**
         * 执行计算。
         *
         * @return 计算结果
         * @throws Exception 受检异常由本类统一处理
         */
        T call() throws Exception;
    }

    /** 可能抛出受检异常、无返回值的动作体。 */
    @FunctionalInterface
    public interface RunnableBody {
        /**
         * 执行动作。
         *
         * @throws Exception 受检异常由本类统一处理
         */
        void run() throws Exception;
    }

    private ExceptionBoundary() {
    }

    /**
     * 执行计算：受检异常转换为 {@link IllegalStateException}，运行时异常原样抛出。
     *
     * @param action 动作描述，进入异常消息与日志，便于定位
     * @param body   计算体
     * @param <T>    结果类型
     * @return 计算结果
     */
    public static <T> T call(String action, Body<T> body) {
        return dispatch(action, null, body);
    }

    /**
     * 执行无返回值的动作：受检异常转换为 {@link IllegalStateException}。
     *
     * <p>用于「本身不需要返回值」的桥接调用，避免调用点为了配合泛型而写
     * {@code return null}（G.MET.06 禁止方法返回 null）。
     *
     * @param action 动作描述
     * @param body   动作体
     */
    public static void call(String action, RunnableBody body) {
        dispatch(action, null, () -> {
            body.run();
            return null;
        });
    }

    /**
     * 执行无返回值的动作：失败交给 {@code onFailure} 处理，成功直接返回。
     *
     * @param action    动作描述
     * @param onFailure 失败兜底，收到捕获到的异常
     * @param body      动作体
     */
    public static void recoverRun(String action, Consumer<Throwable> onFailure, RunnableBody body) {
        if (onFailure == null) {
            throw new IllegalArgumentException("onFailure must not be null");
        }
        dispatch(action, t -> {
            onFailure.accept(t);
            return null;
        }, () -> {
            body.run();
            return null;
        });
    }

    /**
     * 执行无返回值的清理动作并返回失败原因（成功返回 {@code null}）。
     *
     * @param action 动作描述
     * @param body   动作体
     * @return 失败原因，成功时为 {@code null}
     */
    public static Throwable attemptRun(String action, RunnableBody body) {
        AtomicReference<Throwable> failure = new AtomicReference<>();
        dispatch(action, t -> {
            failure.set(t);
            return null;
        }, () -> {
            body.run();
            return null;
        });
        return failure.get();
    }

    /**
     * 执行计算：任意异常交给 {@code onFailure} 决定返回值或重新抛出。
     *
     * @param action    动作描述，进入日志
     * @param onFailure 兜底函数；入参为捕获到的异常，可以返回默认值，也可以直接抛出领域异常
     * @param body      计算体
     * @param <T>       结果类型
     * @return 计算结果或 {@code onFailure} 的返回值
     */
    public static <T> T recover(String action, Function<Throwable, T> onFailure, Body<T> body) {
        if (onFailure == null) {
            throw new IllegalArgumentException("onFailure must not be null");
        }
        return dispatch(action, onFailure, body);
    }

    /**
     * 执行清理类动作并返回其失败原因（成功返回 {@code null}）。
     *
     * <p>用于「失败不能中断后续清理」的场景（destroy/unregister 等）：失败原因交给调用方
     * 汇总，{@link Error} 也会被收集而不是向上抛。
     *
     * @param action 动作描述
     * @param body   计算体，返回值不作要求（允许返回 native void 方法的结果）
     * @return 失败原因，成功时为 {@code null}
     */
    public static Throwable attempt(String action, Body<?> body) {
        AtomicReference<Throwable> failure = new AtomicReference<>();
        dispatch(action, t -> {
            failure.set(t);
            return null;
        }, () -> {
            body.call();
            return null;
        });
        return failure.get();
    }

    private static <T> T dispatch(String action, Function<Throwable, T> onFailure, Body<T> body) {
        try {
            return body.call();
        } catch (Throwable t) {
            if (onFailure == null) {
                if (t instanceof Error error) {
                    throw error;
                }
                if (t instanceof RuntimeException re) {
                    throw re;
                }
                Loggers.AGENT.error("exception boundary: " + action + " failed: " + t);
                throw new IllegalStateException(action + " failed: " + t.getMessage(), t);
            }
            Loggers.AGENT.debug("exception boundary: " + action + " failed, falling back: " + t);
            return onFailure.apply(t);
        }
    }
}
