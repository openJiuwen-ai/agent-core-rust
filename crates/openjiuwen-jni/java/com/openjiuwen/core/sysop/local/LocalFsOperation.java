/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop.local;

import com.openjiuwen.core.sysop.BaseFsOperation;
import com.openjiuwen.core.sysop.OperationMode;
import com.openjiuwen.core.sysop.result.ListFilesResult;
import com.openjiuwen.core.sysop.result.ReadFileData;
import com.openjiuwen.core.sysop.result.ReadFileResult;
import com.openjiuwen.core.sysop.result.SearchFilesResult;
import com.openjiuwen.core.sysop.result.WriteFileData;
import com.openjiuwen.core.sysop.result.WriteFileResult;
import com.openjiuwen.jni.JniSysOperation;
import com.google.gson.Gson;
import com.google.gson.reflect.TypeToken;

import java.lang.reflect.Type;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Local FS operation — delegates to the Rust {@code SysOperationRuntime} via
 * {@link JniSysOperation}. Returns {@code ReadFileResult}/{@code WriteFileResult}
 * /{@code ListFilesResult}/{@code SearchFilesResult} whose {@code code}/
 * {@code message}/{@code data} fields the harness tools read reflectively.
 *
 * <p>Only the methods jiuwen_sa_java's harness tools call are implemented;
 * the others (upload/download/streaming) are not declared on the slim
 * {@link BaseFsOperation} and are therefore not overridden here.
 */
public class LocalFsOperation extends BaseFsOperation {

    private static final Gson GSON = new Gson();
    private static final Type LIST_MAP_TYPE = new TypeToken<List<Map<String, Object>>>() {}.getType();

    private final long handle;

    public LocalFsOperation(long handle) {
        super("fs", OperationMode.LOCAL, "local filesystem operations", null);
        this.handle = handle;
    }

    @Override
    public ReadFileResult readFile(String path, String mode, Integer head, Integer tail,
                                   int[] lineRange, String encoding, int chunkSize,
                                   Map<String, Object> options) {
        String enc = encoding != null ? encoding : "UTF-8";
        String json = JniSysOperation.get().nativeReadFile(handle, path, enc);
        Envelope env = GSON.fromJson(json, Envelope.class);
        if (env.code != 0 || env.data == null) {
            return ReadFileResult.failure(env.message != null ? env.message : "read_file failed");
        }
        ReadFileData data = GSON.fromJson(env.data, ReadFileData.class);
        return ReadFileResult.success(data);
    }

    @Override
    public WriteFileResult writeFile(String path, Object content, String mode,
                                     boolean prependNewline, boolean appendNewline,
                                     boolean createIfNotExist, String permissions,
                                     String encoding, Map<String, Object> options) {
        String contentStr = content == null ? "" : String.valueOf(content);
        String json = JniSysOperation.get().nativeWriteFile(handle, path, contentStr);
        Envelope env = GSON.fromJson(json, Envelope.class);
        if (env.code != 0 || env.data == null) {
            return new WriteFileResult(env.code, env.message, null);
        }
        WriteFileData data = GSON.fromJson(env.data, WriteFileData.class);
        return WriteFileResult.success(data);
    }

    @Override
    public ListFilesResult listFiles(String path, boolean recursive, Integer maxDepth,
                                     String sortBy, boolean sortDescending,
                                     List<String> fileTypes, Map<String, Object> options) {
        int depth = maxDepth != null ? maxDepth : 1;
        String json = JniSysOperation.get().nativeListFiles(handle, path, recursive, depth);
        Envelope env = GSON.fromJson(json, Envelope.class);
        if (env.code != 0 || env.data == null) {
            return new ListFilesResult(env.code, env.message, new ArrayList<>());
        }
        List<Map<String, Object>> raw = GSON.fromJson(env.data, LIST_MAP_TYPE);
        return ListFilesResult.success(new ArrayList<>(raw));
    }

    @Override
    public SearchFilesResult searchFiles(String path, String pattern, List<String> excludePatterns) {
        String json = JniSysOperation.get().nativeSearchFiles(handle, path, pattern);
        Envelope env = GSON.fromJson(json, Envelope.class);
        if (env.code != 0 || env.data == null) {
            return new SearchFilesResult(env.code, env.message, new ArrayList<>());
        }
        List<Map<String, Object>> raw = GSON.fromJson(env.data, LIST_MAP_TYPE);
        return SearchFilesResult.success(new ArrayList<>(raw));
    }

    /** JSON envelope returned by the Rust side. */
    private static class Envelope {
        int code;
        String message;
        com.google.gson.JsonElement data;
    }
}
