package com.openjiuwen.core.sysop.result;

import lombok.NoArgsConstructor;
import lombok.experimental.SuperBuilder;
import java.util.List;

@SuperBuilder
@NoArgsConstructor
public class ListFilesResult extends BaseResult<List<Object>> {
    public ListFilesResult(int code, String message, List<Object> data) {
        super(code, message, data);
    }
    public static ListFilesResult success(List<Object> data) {
        return new ListFilesResult(0, "ok", data);
    }
}
