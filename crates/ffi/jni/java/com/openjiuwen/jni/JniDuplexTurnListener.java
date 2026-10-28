package com.openjiuwen.jni;

/**
 * Listener for duplex {@code TURN_*} events.
 *
 * <p>Events are delivered on the {@link JniDuplexTurnRuntime} dispatch daemon,
 * never on the producer thread. The JSON payload mirrors the Rust event:
 * {@code {"apiVersion":1,"type":"TURN_MERGED","turnId":...,"sessionId":...,
 * "payload":{...},"tsMs":...}}.
 */
@FunctionalInterface
public interface JniDuplexTurnListener {

    void onEvent(String eventJson);
}
