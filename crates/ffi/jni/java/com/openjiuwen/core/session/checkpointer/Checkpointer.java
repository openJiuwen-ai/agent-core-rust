/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.session.checkpointer;

import com.openjiuwen.core.session.BaseSession;

/**
 * Checkpointer interface — session-state persistence contract.
 *
 * <p>本地双工智能体可通过 DuplexReActAgent.withHistoryStore 显式绑定实例专用存储。
 * save、recover 和 clear 操作同一个作用域键，保存值为 Rust 编码的 JSON 字符串。
 * 存储须支持多线程调用，不得等待当前会话。pre/post 和 interrupt 默认不执行额外操作。
 */
public interface Checkpointer {

    /** Persist session state under {@code sessionId}. */
    void save(String sessionId, Object state);

    /** Recover session state for {@code sessionId} (null if none). */
    Object recover(String sessionId);

    /** Clear persisted state for {@code sessionId}. */
    void clear(String sessionId);

    /** Pre-agent execution hook (default no-op until Rust checkpointer wired). */
    default void preAgentExecute(BaseSession session, Object inputs) {
    }

    /** Post-agent execution hook (default no-op until Rust checkpointer wired). */
    default void postAgentExecute(BaseSession session) {
    }

    /** Interrupt agent execution for interaction (default no-op until Rust checkpointer wired). */
    default void interruptAgentExecute(BaseSession session) {
    }
}
