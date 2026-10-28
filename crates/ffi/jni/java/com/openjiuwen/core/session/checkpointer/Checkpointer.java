/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.session.checkpointer;

import com.openjiuwen.core.session.BaseSession;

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
 *
 * <p>The pre/post-agent and interrupt hooks ({@link #preAgentExecute},
 * {@link #postAgentExecute}, {@link #interruptAgentExecute}) are default no-ops
 * so that the delegator skeletons ({@code AgentSessionApi.preRun/postRun},
 * {@code SimpleAgentInteraction.waitUserInputs}) compile and run against any
 * checkpointer. The behavioral backing lands in Phase 3d when the Rust
 * checkpointer is wired through JNI.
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
