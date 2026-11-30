package com.openjiuwen.core.sysop.result;

import lombok.Data;
import lombok.NoArgsConstructor;
import lombok.AllArgsConstructor;
import lombok.experimental.SuperBuilder;

/** Code-execution payload — fields {@code CodeTool} reads reflectively. */
@Data
@NoArgsConstructor
@AllArgsConstructor
@SuperBuilder
public class ExecuteCodeData {
    private String codeContent;
    private String language;
    private Integer exitCode;
    private String stdout = "";
    private String stderr = "";
}
