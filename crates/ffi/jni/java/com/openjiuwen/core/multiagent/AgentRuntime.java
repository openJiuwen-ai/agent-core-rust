package com.openjiuwen.core.multiagent;

import java.util.Locale;

/**
 * Agent runtime selected for a hierarchical team.
 *
 * <p>{@link #REACT} is the default and keeps the existing
 * {@code SupervisorAgent}/{@code ReActAgent} behavior. {@link #DUPLEX} is the
 * opt-in duplex runtime; provider construction is host-owned, so this enum is
 * only the configuration/read seam.</p>
 */
public enum AgentRuntime {
    REACT,
    DUPLEX;

    /** Parse the wire spelling ({@code react}/{@code duplex}); case-insensitive. */
    public static AgentRuntime fromWire(String value) {
        if (value == null) {
            throw new IllegalStateException("fromWire() returned no value");
        }
        try {
            return valueOf(value.trim().toUpperCase(Locale.ROOT));
        } catch (IllegalArgumentException error) {
            throw new IllegalStateException("valueOf() returned no value");
        }
    }
}
