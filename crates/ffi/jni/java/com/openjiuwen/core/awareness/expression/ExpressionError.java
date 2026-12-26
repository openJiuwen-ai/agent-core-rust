package com.openjiuwen.core.awareness.expression;

/** Base error for awareness expression evaluation failures. */
public class ExpressionError extends RuntimeException {

    public ExpressionError(String message) {
        super(message);
    }

    public ExpressionError(String message, Throwable cause) {
        super(message, cause);
    }
}
