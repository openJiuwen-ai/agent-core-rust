package com.openjiuwen.core.multiagent;

/** Lifecycle of one duplex team turn (P4/P5). */
public enum TeamTurnStatus {
    ACCEPTED,
    RUNNING,
    SUPERSEDING,
    INPUT_REQUIRED,
    COMPLETED,
    FAILED,
    CANCELLED,
    /** Replaced by a newer foreground user turn; output suppressed. */
    SUPERSEDED;

    /** Parse the wire spelling ({@code ACCEPTED}/{@code INPUT_REQUIRED}/…). */
    public static TeamTurnStatus fromWire(String value) {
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
        return this == COMPLETED || this == FAILED || this == CANCELLED
                || this == SUPERSEDED;
    }
}
