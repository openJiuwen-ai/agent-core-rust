/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.session.checkpointer;

import com.openjiuwen.spi.store.BaseKVStore;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Persistence checkpointer — backed by a {@link BaseKVStore}.
 *
 * <p>Mirrors agent-core-java's {@code PersistenceCheckpointer} (518 LOC in
 * the Java core). <b>STUB</b>: stores the kvStore reference but
 * {@link #save}/{@link #recover}/{@link #clear} are no-ops — the Rust
 * ReActAgent does not currently checkpoint (fresh session per invoke/stream).
 * jiuwen_sa_java only constructs this and sets it as the default checkpointer;
 * the methods would be called by the Rust core once a real checkpointer is
 * wired through JNI (future tier). The kvStore is held so a future Rust-backed
 * impl can reuse it.
 */
public class PersistenceCheckpointer implements Checkpointer {

    private static final Logger log = LoggerFactory.getLogger(PersistenceCheckpointer.class);

    private final BaseKVStore kvStore;

    public PersistenceCheckpointer(BaseKVStore kvStore) {
        this.kvStore = kvStore;
        log.debug("PersistenceCheckpointer created (stub — persistence deferred to future tier; kvStore={})",
                kvStore != null ? kvStore.getClass().getName() : "null");
    }

    public BaseKVStore getKvStore() {
        return kvStore;
    }

    @Override
    public void save(String sessionId, Object state) {
        log.debug("save(stub) sessionId={} — persistence not yet wired on rust backend", sessionId);
    }

    @Override
    public Object recover(String sessionId) {
        log.debug("recover(stub) sessionId={} — persistence not yet wired on rust backend", sessionId);
        return null;
    }

    @Override
    public void clear(String sessionId) {
        log.debug("clear(stub) sessionId={} — persistence not yet wired on rust backend", sessionId);
    }
}
