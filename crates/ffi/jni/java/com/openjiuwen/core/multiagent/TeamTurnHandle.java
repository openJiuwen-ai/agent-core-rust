package com.openjiuwen.core.multiagent;

import com.fasterxml.jackson.databind.JsonNode;

/** Handle returned by {@link DuplexTeamRuntime#startTurn(String, String)}. */
public record TeamTurnHandle(String turnId, TeamTurnStatus status) {

    static TeamTurnHandle fromJson(JsonNode root) {
        String turnId = root.path("turnId").asText(null);
        if (turnId == null || turnId.isEmpty()) {
            throw new MultiAgentException("TURN_INVALID_REQUEST",
                    "nativeStartTurn returned no turnId");
        }
        TeamTurnStatus status = TeamTurnStatus.fromWire(root.path("status").asText(null));
        return new TeamTurnHandle(turnId,
                status == null ? TeamTurnStatus.ACCEPTED : status);
    }
}
