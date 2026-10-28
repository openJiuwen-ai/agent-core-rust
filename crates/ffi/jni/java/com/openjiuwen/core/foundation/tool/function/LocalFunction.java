/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.foundation.tool.function;

import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;

import java.util.Iterator;
import java.util.Map;
import java.util.function.Function;

/**
 * Local function tool that wraps a Java {@link Function} as a tool.
 * <p>
 * Mirrors agent-core-java's {@code LocalFunction} class. The wrapped function
 * receives input as a {@code Map<String, Object>} and returns the result.
 */
public class LocalFunction extends Tool {

    private final Function<Map<String, Object>, Object> func;

    /**
     * Create a local function tool.
     *
     * @param card the tool card configuration
     * @param func the function to wrap; must not be null
     */
    public LocalFunction(ToolCard card, Function<Map<String, Object>, Object> func) {
        super(card);
        if (func == null) {
            throw new IllegalArgumentException("func must not be null for card: " + card);
        }
        this.func = func;
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception {
        return func.apply(inputs);
    }

    @Override
    public Iterator<Object> stream(Map<String, Object> inputs, Map<String, Object> kwargs) throws Exception {
        Object result = func.apply(inputs);
        // If the function returns an Iterator, yield it directly
        if (result instanceof Iterator<?> iterator) {
            @SuppressWarnings("unchecked")
            Iterator<Object> typedIterator = (Iterator<Object>) iterator;
            return typedIterator;
        }
        // If the function returns an Iterable, convert to iterator
        if (result instanceof Iterable<?> iterable) {
            @SuppressWarnings("unchecked")
            Iterator<Object> typedIterator = ((Iterable<Object>) iterable).iterator();
            return typedIterator;
        }
        throw new UnsupportedOperationException(
                "LocalFunction stream requires func to return Iterator or Iterable, not "
                        + (result != null ? result.getClass().getName() : "null")
                        + " (card: " + card.getName() + ")");
    }

    /** Get the underlying function. */
    public Function<Map<String, Object>, Object> getFunc() { return func; }
}
