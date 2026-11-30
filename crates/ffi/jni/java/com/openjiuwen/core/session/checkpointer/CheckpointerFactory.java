/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.session.checkpointer;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Checkpointer factory — holds the process-default {@link Checkpointer}.
 *
 * <p>Mirrors agent-core-java's {@code CheckpointerFactory}. <b>STUB</b>:
 * unlike agent-core-java's static init block (which hard-imports
 * {@code RedisCheckpointer}), this version has NO static Redis dependency —
 * the default is a no-op in-memory checkpointer until
 * {@link #setDefaultCheckpointer(Checkpointer)} is called.
 */
public class CheckpointerFactory {

    private static final Logger log = LoggerFactory.getLogger(CheckpointerFactory.class);

    private static volatile Checkpointer defaultCheckpointer = new NoopCheckpointer();

    private CheckpointerFactory() {
    }

    /** Set the process-default checkpointer (called by jiuwen_sa_java Main). */
    public static void setDefaultCheckpointer(Checkpointer checkpointer) {
        if (checkpointer != null) {
            defaultCheckpointer = checkpointer;
            log.debug("default checkpointer set: {}", checkpointer.getClass().getName());
        }
    }

    /** Get the process-default checkpointer (never null). */
    public static Checkpointer getCheckpointer() {
        return defaultCheckpointer;
    }

    /** No-op default checkpointer used until setDefaultCheckpointer is called. */
    static class NoopCheckpointer implements Checkpointer {
        @Override public void save(String sessionId, Object state) { }
        @Override public Object recover(String sessionId) { return null; }
        @Override public void clear(String sessionId) { }
    }
}
