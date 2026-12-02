/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.harness.tools;

import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.sysop.SysOperation;
import com.openjiuwen.core.sysop.result.ExecuteCodeData;
import com.openjiuwen.core.sysop.result.ExecuteCodeResult;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Minimal harness code execution tool.
 *
 * <p>Mirrors Python's code tool in
 * {@code openjiuwen.harness.tools.code}.
 */
public class CodeTool extends AbstractHarnessTool {

    public CodeTool(SysOperation sysOperation) {
        super(toolCard("harness.code", "code", "Execute source code snippets in the configured runtime."),
                sysOperation);
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Map<String, Object> kwargs) {
        String code = stringValue(inputs.get("code"));
        String language = stringValue(inputs.getOrDefault("language", "python"));
        int timeout = intValue(inputs.get("timeout"), 300);
        if (code.isBlank()) {
            return new ToolOutput(false, null, "code cannot be empty");
        }
        ExecuteCodeResult result = sysOperation.code().executeCode(code, language, timeout, Map.of(), Map.of());
        // 结果类型是强类型的，直接用 getter，不再按字段名反射。
        ExecuteCodeData payload = result.getData();
        if (payload == null || result.getCode() != StatusCode.SUCCESS.getCode()) {
            return new ToolOutput(false, null, result.getMessage());
        }
        Map<String, Object> data = new LinkedHashMap<>();
        data.put("stdout", payload.getStdout());
        data.put("stderr", payload.getStderr());
        Integer exitCode = payload.getExitCode();
        data.put("exit_code", exitCode);
        data.put("language", payload.getLanguage());
        boolean succeeded = exitCode != null && exitCode == 0;
        return new ToolOutput(succeeded, data, succeeded ? null : payload.getStderr());
    }

    private static int intValue(Object value, int defaultValue) {
        if (value instanceof Number number) {
            return number.intValue();
        }
        try {
            return value != null ? Integer.parseInt(String.valueOf(value)) : defaultValue;
        } catch (NumberFormatException e) {
            return defaultValue;
        }
    }

    private static String stringValue(Object value) {
        return value == null ? "" : String.valueOf(value);
    }
}
