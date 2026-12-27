package com.openjiuwen.core.awareness.expression;

/** Raised when the expression cannot be parsed. */
public class ExpressionSyntaxError extends ExpressionError {

    public ExpressionSyntaxError(String message) {
        super(message);
    }

    public ExpressionSyntaxError(String message, Throwable cause) {
        super(message, cause);
    }
}
