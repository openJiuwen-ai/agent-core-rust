package com.openjiuwen.jni;

import com.openjiuwen.spi.store.BaseKVStore;

/**
 * JNI entry point for installing a process-global checkpointer backed by a
 * Java {@link BaseKVStore} (e.g. {@code SqliteKVStore}).
 *
 * <p>Call {@link #setDefault(BaseKVStore)} once at startup (before any
 * ReActAgent runs). The Rust core wraps the KV store in a
 * {@code JniKvStoreCheckpointer} and uses it to persist conversation
 * messages across sessions and process restarts. If never called, sessions
 * fall back to an in-memory checkpointer (no persistence).
 *
 * <p>Mirrors Java's {@code CheckpointerFactory.setDefaultCheckpointer} /
 * Python's {@code CheckpointerFactory.set_default_checkpointer} on the Rust
 * backend: a single process-wide checkpointer shared by all sessions.
 */
public final class JniCheckpointer {

    static {
        // ReActAgent's static block loads the native lib; this static block
        // runs only if JniCheckpointer is touched first, so ensure the lib
        // is loaded here too (idempotent — NativeLibLoader.load() is a no-op
        // if the same lib is already loaded by the same classloader).
        NativeLibLoader.load();
    }

    private JniCheckpointer() {}

    /**
     * Install {@code kvStore} as the process-default checkpointer storage.
     *
     * @param kvStore the Java-side KV store (e.g. {@code SqliteKVStore});
     *                pass {@code null} to skip (sessions stay in-memory)
     */
    public static native void nativeSetDefault(BaseKVStore kvStore);

    /** Convenience: install {@code kvStore} as the default checkpointer. */
    public static void setDefault(BaseKVStore kvStore) {
        nativeSetDefault(kvStore);
    }
}
