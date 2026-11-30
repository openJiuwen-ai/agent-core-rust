package com.openjiuwen.core.sysop.result;

import lombok.Data;
import lombok.NoArgsConstructor;
import lombok.AllArgsConstructor;
import lombok.experimental.SuperBuilder;

@Data
@NoArgsConstructor
@AllArgsConstructor
@SuperBuilder
public class ExecuteCmdData {
    private String command;
    private Integer exitCode;
    private String stdout = "";
    private String stderr = "";
}
