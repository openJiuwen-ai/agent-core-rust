/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.harness.tools;

import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.sysop.SysOperation;
import com.openjiuwen.core.sysop.result.ReadFileData;
import com.openjiuwen.core.sysop.result.ReadFileResult;
import com.openjiuwen.harness.tools.filesystem.FileReadRegistry;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Minimal file read tool.
 *
 * <p>Mirrors Python's filesystem tool behaviors in
 * {@code openjiuwen.harness.tools.filesystem}.
 */
public class ReadFileTool extends AbstractHarnessTool {

    public ReadFileTool(SysOperation sysOperation) {
        super(toolCard("harness.read_file", "read_file", "Read a file from the workspace."), sysOperation);
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Map<String, Object> kwargs) {
        String path = firstNonBlank(inputs.get("path"), inputs.get("file_path"));
        if (path.isBlank()) {
            return new ToolOutput(false, null, "path cannot be empty");
        }
        ReadFileResult result = sysOperation.fs().readFile(new com.openjiuwen.core.sysop.BaseFsOperation.ReadFileSpec(path, "text", null, null, null, "UTF-8", 0, Map.of()));
        // 结果类型是强类型的，直接用 getter，不再按字段名反射。
        ReadFileData payload = result.getData();
        if (payload == null || result.getCode() != StatusCode.SUCCESS.getCode()) {
            return new ToolOutput(false, null, result.getMessage());
        }
        Map<String, Object> data = new LinkedHashMap<>();
        String resolvedPath = payload.getPath();
        data.put("path", resolvedPath);
        Object content = payload.getContent();
        String textContent = content != null ? String.valueOf(content) : null;
        data.put("content", textContent);
        FileReadRegistry.remember(resolvedPath, textContent);
        return new ToolOutput(true, data, null);
    }

    private static String stringValue(Object value) {
        return value == null ? "" : String.valueOf(value);
    }

    private static String firstNonBlank(Object first, Object second) {
        String firstText = stringValue(first);
        return firstText.isBlank() ? stringValue(second) : firstText;
    }
}
