package com.openjiuwen.core.multiagent;

/**
 * Receives async team events.
 *
 * <p>{@code TEAM_MERGED} is the single broadcast entry point: its payload carries
 * the supervisor's final {@code output}, the collected {@code workers}, and any
 * worker {@code errors}. Callers should speak only {@code output}, never each
 * worker result.
 */
@FunctionalInterface
public interface AgentTeamListener {
    void onEvent(String eventJson);
}
