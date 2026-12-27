package com.openjiuwen.core.awareness.expression;

import com.openjiuwen.jni.JniSession;
import java.util.Map;

/** 使用 Rust 条件引擎计算宿主提供的表达式。 */
public final class ExpressionEngine {
    private ExpressionEngine() {}

    private record Evaluation(boolean value, boolean syntax, String error) {}

    /** 空条件恒为真；变量支持完整占位符键和裸键，前者优先。 */
    public static boolean evaluate(String expression, Map<String,?> variables) {
        if (expression == null || expression.isEmpty()) return true;
        if (expression.length() > 5000) throw new ExpressionEvalError("expression length exceeds maximum allowed length of 5000");
        var result = JniSession.sync(0, "expression", Map.of("expression", expression,
                "variables", variables == null ? Map.of() : variables), Evaluation.class);
        if (result.error() == null) return result.value();
        if (result.syntax()) throw new ExpressionSyntaxError(result.error());
        throw new ExpressionEvalError(result.error());
    }

    public static boolean evaluate(String expression) {
        return evaluate(expression, Map.of());
    }
}
