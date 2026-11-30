package com.openjiuwen.jni;

/**
 * Receives async team events from the native runtime.
 *
 * <p>Events are JSON strings with the shape documented in
 * {@code JniAgentTeamRuntime}: {@code TEAM_STARTED}, {@code AGENT_STARTED},
 * {@code AGENT_COMPLETED}, {@code AGENT_FAILED}, {@code TEAM_MERGED},
 * {@code TEAM_COMPLETED}, {@code TEAM_FAILED}, {@code TEAM_CANCELLED},
 * {@code TEAM_LATE}.
 *
 * <p>Callbacks run on the runtime's single-thread daemon executor, never on a
 * JNI caller thread or a Rust worker thread.
 */
@FunctionalInterface
public interface JniAgentTeamListener {
    void onEvent(String eventJson);
}
