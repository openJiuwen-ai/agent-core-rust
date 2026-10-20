package com.openjiuwen.core.multiagent;

import java.util.List;

/**
 * Snapshot of one duplex turn.
 *
 * @param turnSessionId per-turn agent session id ({@code sessionId#turnId})
 * @param workerTaskIds P2P worker invocations recorded for this turn
 */
public record TeamTurnSnapshot(String turnId, String sessionId, String turnSessionId,
                               TeamTurnStatus status, List<String> workerTaskIds,
                               long startedAtMs, long updatedAtMs) {
}
