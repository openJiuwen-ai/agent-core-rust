package com.openjiuwen.core.sysop.result;

import lombok.NoArgsConstructor;
import lombok.experimental.SuperBuilder;

@SuperBuilder
@NoArgsConstructor
public class ExecuteCodeResult extends BaseResult<ExecuteCodeData> {
    public ExecuteCodeResult(int code, String message, ExecuteCodeData data) {
        super(code, message, data);
    }
    public static ExecuteCodeResult success(ExecuteCodeData data) {
        return new ExecuteCodeResult(0, "ok", data);
    }
    public static ExecuteCodeResult failure(String message, ExecuteCodeData data) {
        return new ExecuteCodeResult(1, message, data);
    }
}
