package com.openjiuwen.core.multiagent;

/** Lifecycle of one asynchronous team turn. */
public enum AgentTeamStatus {
    ACCEPTED,
    RUNNING,
    COMPLETED,
    FAILED,
    CANCELLED,
    LATE;

    /** Parse the wire spelling; {@code null} for an unknown value. */
    public static AgentTeamStatus fromWire(String value) {
        if (value == null) {
            return null;
        }
        try {
            return valueOf(value);
        } catch (IllegalArgumentException error) {
            return null;
        }
    }

    public boolean isTerminal() {
        return this == COMPLETED || this == FAILED || this == CANCELLED || this == LATE;
    }
}
