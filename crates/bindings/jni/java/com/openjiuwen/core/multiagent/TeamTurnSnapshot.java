package com.openjiuwen.core.multiagent;

import java.util.List;

/**
 * Snapshot of one duplex turn.
 *
 * @param kind {@code foreground} or {@code background_completion}
 * @param supersededBy the newer turn id when this turn was superseded
 * @param hostTaskIds React host task ids observed for this turn
 * @param turnSessionId per-turn team session id ({@code sessionId#turnId})
 * @param workerTaskIds P2P worker invocations recorded for this turn
 */
public record TeamTurnSnapshot(String turnId, String sessionId, String turnSessionId,
                               TeamTurnStatus status, String kind, String supersededBy,
                               List<String> hostTaskIds, List<String> workerTaskIds,
                               long startedAtMs, long updatedAtMs) {
}
