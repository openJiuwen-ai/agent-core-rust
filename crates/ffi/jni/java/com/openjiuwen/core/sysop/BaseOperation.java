/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop;

import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.sysop.config.LocalWorkConfig;
import lombok.Data;
import lombok.NoArgsConstructor;
import lombok.AllArgsConstructor;

import java.util.List;

/**
 * Base class for system operations.
 * <p>
 * Slim version of agent-core-java's {@code BaseOperation}. Holds the
 * name/mode/description/runConfig fields; {@code listTools()} returns an
 * empty list (jiuwen_sa_java never calls it — the harness tools invoke the
 * fs/code/shell methods directly, and SkillRegistrar surfaces cards via
 * {@code ResourceMgr.getSysOpToolCards}, not via {@code listTools()}).
 */
@Data
@NoArgsConstructor

public abstract class BaseOperation {
    private String name;
    private OperationMode mode;
    private String description;
    private Object runConfig;

    protected BaseOperation(String name, OperationMode mode, String description, Object runConfig) {
        this.name = name;
        this.mode = mode;
        this.description = description;
        this.runConfig = runConfig;
    }

    /** Not used by jiuwen_sa_java — returns an empty list. */
    public List<ToolCard> listTools() {
        return List.of();
    }
}
