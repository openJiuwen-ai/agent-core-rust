/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop.local;

import com.openjiuwen.core.sysop.BaseCodeOperation;
import com.openjiuwen.core.sysop.OperationMode;
import com.openjiuwen.core.sysop.result.ExecuteCodeData;
import com.openjiuwen.core.sysop.result.ExecuteCodeResult;
import com.openjiuwen.jni.JniSysOperation;
import com.google.gson.Gson;

import java.util.Map;

/**
 * Local code operation — delegates to the Rust {@code SysOperationRuntime}
 * via {@link JniSysOperation}. {@code CodeTool} reads {@code stdout}/
 * {@code stderr}/{@code exitCode}/{@code language} reflectively from the
 * {@link ExecuteCodeData} payload.
 */
public class LocalCodeOperation extends BaseCodeOperation {

    private static final Gson GSON = new Gson();
    private final long handle;

    public LocalCodeOperation(long handle) {
        super("code", OperationMode.LOCAL, "local code execution", null);
        this.handle = handle;
    }

    @Override
    public ExecuteCodeResult executeCode(String code, String language, int timeout,
                                         Map<String, String> environment, Map<String, Object> options) {
        String lang = language != null ? language : "python";
        String json = JniSysOperation.get().nativeExecuteCode(handle, code, lang, timeout);
        Envelope env = GSON.fromJson(json, Envelope.class);
        if (env.code != 0 || env.data == null) {
            return ExecuteCodeResult.failure(env.message != null ? env.message : "executeCode failed", null);
        }
        ExecuteCodeData data = GSON.fromJson(env.data, ExecuteCodeData.class);
        return ExecuteCodeResult.success(data);
    }

    private static class Envelope {
        int code;
        String message;
        com.google.gson.JsonElement data;
    }
}
