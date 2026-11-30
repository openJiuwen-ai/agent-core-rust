/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop;

import com.openjiuwen.core.sysop.local.LocalCodeOperation;
import com.openjiuwen.core.sysop.local.LocalFsOperation;
import com.openjiuwen.core.sysop.local.LocalShellOperation;
import com.openjiuwen.jni.JniSysOperation;
import com.google.gson.Gson;

/**
 * System-operation facade — entry point for fs/code/shell execution.
 * <p>
 * Mirrors agent-core-java's {@code SysOperation}. Constructed from a
 * {@link SysOperationCard}; creates a Rust {@code SysOperationRuntime} (via
 * the {@link JniSysOperation} native bridge) and holds its handle. The
 * {@link #fs()}/{@link #code()}/{@link #shell()} accessors return Java sub-op
 * wrappers that delegate to the Rust runtime through JNI.
 *
 * <p>Unlike agent-core-java's lazy {@code OperationRegistry}-based
 * {@code getOperation(name)}, here we eagerly construct the three sub-ops
 * (LOCAL mode only — SANDBOX is not supported by the Rust runtime and throws
 * if the card requests it). This matches the user decision "core logic in
 * Rust, Java is glue".
 */
public class SysOperation {

    private static final Gson GSON = new Gson();

    private final SysOperationCard card;
    private final long nativeHandle;
    private final BaseFsOperation fsOp;
    private final BaseCodeOperation codeOp;
    private final BaseShellOperation shellOp;

    public SysOperation(SysOperationCard card) {
        if (card == null) {
            throw new IllegalArgumentException("SysOperationCard must not be null");
        }
        this.card = card;
        // Build the card JSON the Rust side expects: {id, mode, work_config}.
        // work_config is the LocalWorkConfig serialized to {work_dir: ...}.
        java.util.Map<String, Object> cardJson = new java.util.LinkedHashMap<>();
        cardJson.put("id", card.getId());
        cardJson.put("mode", card.getMode() != null ? card.getMode().getValue() : "local");
        java.util.Map<String, Object> workConfig = new java.util.LinkedHashMap<>();
        if (card.getWorkConfig() != null && card.getWorkConfig().getWorkDir() != null) {
            workConfig.put("work_dir", card.getWorkConfig().getWorkDir());
        }
        cardJson.put("work_config", workConfig);
        String json = GSON.toJson(cardJson);
        this.nativeHandle = JniSysOperation.get().nativeCreate(json);
        this.fsOp = new LocalFsOperation(nativeHandle);
        this.codeOp = new LocalCodeOperation(nativeHandle);
        this.shellOp = new LocalShellOperation(nativeHandle);
    }

    public BaseFsOperation fs() {
        return fsOp;
    }

    public BaseCodeOperation code() {
        return codeOp;
    }

    public BaseShellOperation shell() {
        return shellOp;
    }

    public OperationMode getMode() {
        return card.getMode();
    }

    public String getWorkDir() {
        if (!(card.getWorkConfig() != null)) {
            throw new IllegalStateException("getWorkDir() returned no value");
        }
        return card.getWorkConfig().getWorkDir();
    }

    public String getIsolationKeyTemplate() {
        return ""; // LOCAL mode → no isolation key
    }

    /** The underlying card. */
    public SysOperationCard getCard() {
        return card;
    }

    /** Native handle (for ResourceMgr to thread through, if needed). */
    public long getNativeHandle() {
        return nativeHandle;
    }

    /** 显式释放 native 资源；finalize 机制已废弃（JEP 421），不再实现。 */
    public void destroy() {
        if (nativeHandle != 0) {
            JniSysOperation.get().nativeDestroy(nativeHandle);
        }
    }
}
