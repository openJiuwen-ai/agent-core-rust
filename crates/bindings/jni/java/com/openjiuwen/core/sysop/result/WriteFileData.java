package com.openjiuwen.core.sysop.result;

import lombok.Data;
import lombok.NoArgsConstructor;
import lombok.AllArgsConstructor;
import lombok.experimental.SuperBuilder;

@Data
@NoArgsConstructor
@AllArgsConstructor
@SuperBuilder
public class WriteFileData {
    private String path;
    private long size;
    private String mode;
}
