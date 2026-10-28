package com.openjiuwen.core.sysop.result;

import lombok.NoArgsConstructor;
import lombok.experimental.SuperBuilder;
import java.util.List;

@SuperBuilder
@NoArgsConstructor
public class SearchFilesResult extends BaseResult<List<Object>> {
    public SearchFilesResult(int code, String message, List<Object> data) {
        super(code, message, data);
    }
    public static SearchFilesResult success(List<Object> data) {
        return new SearchFilesResult(0, "ok", data);
    }
}
