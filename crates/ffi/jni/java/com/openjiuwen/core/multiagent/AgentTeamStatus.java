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
            throw new IllegalStateException("fromWire() returned no value");
        }
        try {
            return valueOf(value);
        } catch (IllegalArgumentException error) {
            throw new IllegalStateException("valueOf() returned no value");
        }
    }

    public boolean isTerminal() {
        return this == COMPLETED || this == FAILED || this == CANCELLED || this == LATE;
    }
}
