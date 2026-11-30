package com.openjiuwen.core.multiagent;

/**
 * Snapshot of one non-terminal team turn, as returned by
 * {@link AgentTeamRuntime#listOpen(String)}.
 *
 * @param deadlineMs relative deadline in milliseconds, or {@code null}
 */
public record AgentTeamSnapshot(String taskId, String sessionId, String teamId,
                                AgentTeamStatus status, long startedAtMs,
                                Long deadlineMs) {
}
