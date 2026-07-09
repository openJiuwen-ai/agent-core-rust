/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.session.checkpointer;

/**
 * Checkpointer interface — session-state persistence contract.
 *
 * <p>Mirrors agent-core-java's {@code Checkpointer}. <b>STUB</b>: the Rust
 * ReActAgent currently does no checkpointing (it builds a fresh session per
 * invoke/stream). jiuwen_sa_java only calls
 * {@code CheckpointerFactory.setDefaultCheckpointer(new PersistenceCheckpointer(kvStore))}
 * — it never invokes {@code save}/{@code recover} directly (the Rust core
 * would, once wired). These methods are here for API compatibility and are
 * no-ops until a real Rust checkpointer is plumbed through (future tier).
 */
public interface Checkpointer {

    /** Persist session state under {@code sessionId}. */
    void save(String sessionId, Object state);

    /** Recover session state for {@code sessionId} (null if none). */
    Object recover(String sessionId);

    /** Clear persisted state for {@code sessionId}. */
    void clear(String sessionId);
}
