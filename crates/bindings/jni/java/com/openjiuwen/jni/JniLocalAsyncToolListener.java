package com.openjiuwen.jni;

/**
 * Receives local async tool events.
 *
 * <p>Events are delivered on the {@code local-async-tool-events} daemon thread,
 * one at a time. Implementations must return quickly; hand long work off to
 * another executor.
 *
 * <p>Event JSON shape:
 * <pre>
 * {
 *   "apiVersion": 1,
 *   "type": "PROGRESS" | "COMPLETED" | "FAILED" | "CANCELLED" | "MERGED" | "LATE",
 *   "taskId": "lat_...",
 *   "sessionId": "session-1",
 *   "mergeGroupId": "turn-3" | null,
 *   "windowId": "mw_..." | null,
 *   "leaderCallId": "call_..." | null,
 *   "payload": { ... },
 *   "tsMs": 0
 * }
 * </pre>
 */
@FunctionalInterface
public interface JniLocalAsyncToolListener {
    void onEvent(String eventJson);
}
