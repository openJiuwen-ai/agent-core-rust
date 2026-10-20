package com.openjiuwen.core.multiagent;

import com.fasterxml.jackson.databind.JsonNode;

/** Handle returned by {@link AgentTeamRuntime#start(String, String)}. */
public record AgentTeamHandle(String taskId, AgentTeamStatus status) {

    static AgentTeamHandle fromJson(JsonNode root) {
        String taskId = root.path("taskId").asText(null);
        if (taskId == null || taskId.isEmpty()) {
            throw new MultiAgentException("TEAM_INVALID_REQUEST",
                    "nativeStart returned no taskId");
        }
        AgentTeamStatus status = AgentTeamStatus.fromWire(root.path("status").asText(null));
        return new AgentTeamHandle(taskId, status == null ? AgentTeamStatus.ACCEPTED : status);
    }
}
