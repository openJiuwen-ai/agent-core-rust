package com.openjiuwen.core.multiagent;

/**
 * Receives duplex {@code TURN_*} events.
 *
 * <p>{@code TURN_MERGED} is the one-speak entry point: its payload carries the
 * turn's merged {@code output} (or {@code suppressed=true} under the
 * {@code drop} output policy) and the turn's {@code workers}. Callers should
 * speak only non-suppressed {@code TURN_MERGED} outputs.
 */
@FunctionalInterface
public interface DuplexTeamListener {
    void onEvent(String eventJson);
}
