/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop;

import com.openjiuwen.core.sysop.result.ExecuteCodeResult;

import java.util.Map;

/**
 * Base code operation.
 * <p>
 * Slim version of agent-core-java's {@code BaseCodeOperation}. Only
 * {@code executeCode} is declared abstract (jiuwen_sa_java's {@code CodeTool}
 * calls the 5-arg non-streaming variant; the streaming variant is omitted).
 */
public abstract class BaseCodeOperation extends BaseOperation {

    protected BaseCodeOperation(String name, OperationMode mode, String description, Object runConfig) {
        super(name, mode, description, runConfig);
    }

    public abstract ExecuteCodeResult executeCode(
            String code, String language, int timeout,
            Map<String, String> environment, Map<String, Object> options);
}
