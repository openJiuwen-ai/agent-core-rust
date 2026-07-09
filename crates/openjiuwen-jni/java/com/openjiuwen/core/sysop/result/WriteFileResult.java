package com.openjiuwen.core.sysop.result;

import lombok.NoArgsConstructor;
import lombok.experimental.SuperBuilder;

@SuperBuilder
@NoArgsConstructor
public class WriteFileResult extends BaseResult<WriteFileData> {
    public WriteFileResult(int code, String message, WriteFileData data) {
        super(code, message, data);
    }
    public static WriteFileResult success(WriteFileData data) {
        return new WriteFileResult(0, "ok", data);
    }
}
