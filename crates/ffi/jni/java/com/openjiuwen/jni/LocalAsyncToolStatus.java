package com.openjiuwen.jni;

import java.util.Locale;

/** Task status mirroring Rust {@code LocalAsyncToolStatus}. */
public enum LocalAsyncToolStatus {
    STARTED,
    RUNNING,
    COMPLETED,
    FAILED,
    CANCELLED,
    LATE,
    ABANDONED;

    /** Terminal states never transition again. */
    public boolean isTerminal() {
        return this == COMPLETED
                || this == FAILED
                || this == CANCELLED
                || this == LATE
                || this == ABANDONED;
    }

    /** Parse the uppercase wire value; returns {@code null} for unknown input. */
    public static LocalAsyncToolStatus fromWire(String wire) {
        if (wire == null) {
            throw new IllegalStateException("fromWire() returned no value");
        }
        String normalized = wire.trim().toUpperCase(Locale.ROOT);
        if (normalized.isEmpty()) {
            throw new IllegalStateException("fromWire() returned no value");
        }
        try {
            return valueOf(normalized);
        } catch (IllegalArgumentException e) {
            throw new IllegalStateException("valueOf() returned no value");
        }
    }
}
