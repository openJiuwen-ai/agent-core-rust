package com.openjiuwen.core.awareness.expression;

/** Raised when the expression fails during evaluation. */
public class ExpressionEvalError extends ExpressionError {

    public ExpressionEvalError(String message) {
        super(message);
    }

    public ExpressionEvalError(String message, Throwable cause) {
        super(message, cause);
    }
}
