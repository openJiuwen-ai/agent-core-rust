/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.foundation.tool;

import com.openjiuwen.core.foundation.tool.schema.ToolInfo;

import java.util.Iterator;
import java.util.Map;

/**
 * Abstract base class for all tools.
 * <p>
 * Defines the contract for tool invocation and streaming.
 * Mirrors agent-core-java's {@code Tool} ABC.
 */
public abstract class Tool {

    /** The tool configuration card. */
    protected final ToolCard card;

    /**
     * Construct a new tool with the given configuration card.
     */
    protected Tool(ToolCard card) {
        if (card == null) {
            throw new IllegalArgumentException("card must not be null");
        }
        if (card.getId() == null || card.getId().isEmpty()) {
            throw new IllegalArgumentException("card id must not be null or empty");
        }
        this.card = card;
    }

    /** Get the tool card. */
    public ToolCard getCard() { return card; }

    /**
     * Execute the tool with provided inputs and return the final result.
     */
    public abstract Object invoke(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception;

    /** Execute the tool with provided inputs (no extra kwargs). */
    public Object invoke(Map<String, Object> inputs) throws Exception {
        return invoke(inputs, Map.of());
    }

    /**
     * Execute the tool and stream incremental results.
     */
    public abstract Iterator<Object> stream(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception;

    /** Execute the tool and stream incremental results (no extra kwargs). */
    public Iterator<Object> stream(Map<String, Object> inputs) throws Exception {
        return stream(inputs, Map.of());
    }
}
