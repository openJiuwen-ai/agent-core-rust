/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop;

import com.openjiuwen.core.sysop.result.ExecuteCmdResult;

import java.util.Map;

/**
 * Base shell operation.
 * <p>
 * Slim version of agent-core-java's {@code BaseShellOperation}. Only
 * {@code executeCmd} is declared abstract (jiuwen_sa_java's {@code CodeTool}
 * does not call shell, but {@code BashTool} in jiuwen_sa_java is a
 * LocalFunction, not a sysop shell tool — so this is here for completeness).
 */
public abstract class BaseShellOperation extends BaseOperation {

    protected BaseShellOperation(String name, OperationMode mode, String description, Object runConfig) {
        super(name, mode, description, runConfig);
    }

    public abstract ExecuteCmdResult executeCmd(
            String command, String cwd, int timeout,
            Map<String, String> environment, Map<String, Object> options);
}
