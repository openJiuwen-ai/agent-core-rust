package com.openjiuwen.core.sysop.result;

import lombok.NoArgsConstructor;
import lombok.experimental.SuperBuilder;

@SuperBuilder
@NoArgsConstructor
public class ExecuteCmdResult extends BaseResult<ExecuteCmdData> {
    public ExecuteCmdResult(int code, String message, ExecuteCmdData data) {
        super(code, message, data);
    }
    public static ExecuteCmdResult success(ExecuteCmdData data) {
        return new ExecuteCmdResult(0, "ok", data);
    }
}
