/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop.local;

import com.openjiuwen.core.sysop.BaseShellOperation;
import com.openjiuwen.core.sysop.OperationMode;
import com.openjiuwen.core.sysop.result.ExecuteCmdData;
import com.openjiuwen.core.sysop.result.ExecuteCmdResult;
import com.openjiuwen.jni.JniSysOperation;
import com.google.gson.Gson;

import java.util.Map;

/**
 * Local shell operation — delegates to the Rust {@code SysOperationRuntime}
 * via {@link JniSysOperation}.
 */
public class LocalShellOperation extends BaseShellOperation {

    private static final Gson GSON = new Gson();
    private final long handle;

    public LocalShellOperation(long handle) {
        super("shell", OperationMode.LOCAL, "local shell execution", null);
        this.handle = handle;
    }

    @Override
    public ExecuteCmdResult executeCmd(String command, String cwd, int timeout,
                                       Map<String, String> environment, Map<String, Object> options) {
        String json = JniSysOperation.get().nativeExecuteCmd(handle, command, cwd, timeout);
        Envelope env = GSON.fromJson(json, Envelope.class);
        if (env.code != 0 || env.data == null) {
            return new ExecuteCmdResult(env.code, env.message, null);
        }
        ExecuteCmdData data = GSON.fromJson(env.data, ExecuteCmdData.class);
        return ExecuteCmdResult.success(data);
    }

    private static class Envelope {
        int code;
        String message;
        com.google.gson.JsonElement data;
    }
}
