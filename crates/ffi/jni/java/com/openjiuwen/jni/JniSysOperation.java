package com.openjiuwen.jni;

/**
 * Native bridge for SysOperation runtime (fs / code / shell execution).
 *
 * <p>Java {@code com.openjiuwen.core.sysop.SysOperation} holds a {@code long}
 * handle returned by {@link #nativeCreate} and calls the fs/code/shell methods
 * here. Each returns a JSON string shaped like agent-core-java's
 * {@code BaseResult}: {@code {"code":0,"message":"ok","data":{...}}}. The
 * harness tools read {@code code}/{@code message}/{@code data} reflectively,
 * so this JSON shape is the contract.
 *
 * <p>The native methods are registered dynamically by the Rust {@code JNI_OnLoad}
 * via {@code register_sysop_methods} (symbols {@code sysop_native_*} in
 * {@code libjiuwenrust_jni.so}).
 */
public class JniSysOperation {

    static {
        NativeLibLoader.load();
    }

    /** Create a SysOperation runtime from a card JSON ({id, mode, work_config}). */
    public native long nativeCreate(String cardJson);

    /** Destroy a runtime, releasing its handle. */
    public native void nativeDestroy(long handle);

    /**
     * Read a file as text.
     *
     * @return JSON {@code {"code":0,"data":{"path","content","mode"}}}
     */
    public native String nativeReadFile(long handle, String path, String encoding);

    /**
     * Write text content to a file (creates or overwrites).
     *
     * @return JSON {@code {"code":0,"data":{"path","size","mode"}}}
     */
    public native String nativeWriteFile(long handle, String path, String content);

    /**
     * List files in a directory.
     *
     * @param recursive  true to walk subdirectories
     * @param maxDepth   max walk depth (1 = top level only)
     * @return JSON {@code {"code":0,"data":[{"path","name","is_dir","size"}, ...]}}
     */
    public native String nativeListFiles(long handle, String path, boolean recursive, int maxDepth);

    /**
     * Search files matching a glob pattern under a path.
     *
     * @return JSON {@code {"code":0,"data":[...]}}
     */
    public native String nativeSearchFiles(long handle, String path, String pattern);

    /**
     * Execute a code snippet in the configured interpreter.
     *
     * @param timeout maximum execution time in seconds (default 300)
     * @return JSON {@code {"code":0,"data":{"code_content","language","exit_code","stdout","stderr"}}}
     */
    public native String nativeExecuteCode(long handle, String code, String language, int timeout);

    /**
     * Execute a shell command via {@code sh -c}.
     *
     * @param cwd    working directory (null/empty → work_dir / inherit)
     * @param timeout maximum execution time in seconds (default 300)
     * @return JSON {@code {"code":0,"data":{"command","exit_code","stdout","stderr"}}}
     */
    public native String nativeExecuteCmd(long handle, String command, String cwd, int timeout);

    /** Lazy singleton — shared across all SysOperation instances. */
    private static final JniSysOperation INSTANCE = new JniSysOperation();

    /** Package-private accessor for the SysOperation facade. */
    public static JniSysOperation get() {
        return INSTANCE;
    }

    private JniSysOperation() {
    }
}
