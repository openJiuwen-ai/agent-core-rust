package com.openjiuwen.core.sysop.result;

import lombok.Data;
import lombok.NoArgsConstructor;
import lombok.AllArgsConstructor;
import lombok.experimental.SuperBuilder;

/** File-read payload — fields the harness {@code ReadFileTool} reads reflectively. */
@Data
@NoArgsConstructor
@AllArgsConstructor
@SuperBuilder
public class ReadFileData {
    private String path;
    /** Content — String (text mode) or byte[] (binary). Harness reads as Object. */
    private Object content;
    private String mode;
}
