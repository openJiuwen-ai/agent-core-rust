package com.openjiuwen.core.sysop.result;

import lombok.NoArgsConstructor;
import lombok.experimental.SuperBuilder;

/** Result of {@code readFile}. {@code data} is a {@link ReadFileData}. */
@SuperBuilder
@NoArgsConstructor
public class ReadFileResult extends BaseResult<ReadFileData> {
    public ReadFileResult(int code, String message, ReadFileData data) {
        super(code, message, data);
    }
    public static ReadFileResult success(ReadFileData data) {
        return new ReadFileResult(0, "ok", data);
    }
    public static ReadFileResult failure(String message) {
        return new ReadFileResult(1, message, null);
    }
}
