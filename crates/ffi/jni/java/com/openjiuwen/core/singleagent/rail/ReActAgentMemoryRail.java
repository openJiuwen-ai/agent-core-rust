package com.openjiuwen.core.singleagent.rail;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.openjiuwen.core.memory.LongTermMemory;
import com.openjiuwen.jni.JniReActAgentMemoryRail;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

/**
 * Explicit assembly of the native ReActAgent memory lifecycle.
 *
 * <pre>{@code
 * ReActAgentMemoryRail rail = new ReActAgentMemoryRail(memory, "assistant");
 * agent.registerRail(rail);
 * // Disables automatic memory without deleting the SQLite data:
 * agent.unregisterRail(rail);
 * }</pre>
 *
 * <p>Two memory facades are accepted. The classic
 * {@code com.openjiuwen.core.memory.LongTermMemory} rides the mainline registry
 * of this AAR. Any facade exposing {@code public String nativeEngineInfo()}
 * (the memory AAR's {@code com.openjiuwen.memory.LongTermMemory}) crosses the
 * .so boundary via a borrowed engine pointer guarded by a build-fingerprint
 * check; the caller keeps the one-liner
 * {@code new ReActAgentMemoryRail(memory, scope, config)} experience either way.</p>
 *
 * <p>The JNI compatibility layer assembles the native memory rail, including
 * recall and asynchronous extraction, through the native agent's generic Rail
 * registration API. It must not be converted into ordinary Java callbacks.
 * The developer owns and closes the memory object.</p>
 */
public final class ReActAgentMemoryRail extends AgentRail implements NativeRailBinding {
    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    /**
     * 本类共享状态的专用锁：不用 {@code synchronized} 方法（锁的是 this，
     * 其它代码可拿同一个 monitor，易踩同步陷阱），也不锁可能来自不可信代码的对象。
     */
    private static final Object LOCK = new Object();

    private final LongTermMemory memory;
    /** 跨 .so 桥门面（memory AAR），与 {@link #memory} 互斥非空。 */
    private final Object bridgeSource;
    /** 反射缓存：bridgeSource 的 nativeEngineInfo()，构造期解析一次。 */
    private final Method bridgeEngineInfo;
    private final String scopeId;
    private final String configJson;
    private final Map<String, String> attachments = new HashMap<>();

    public ReActAgentMemoryRail(LongTermMemory memory, String scopeId) {
        this(memory, scopeId, Map.of());
    }

    public ReActAgentMemoryRail(LongTermMemory memory, String scopeId, Map<String, ?> config) {
        requireAssembly(memory, scopeId, config);
        this.memory = memory;
        this.bridgeSource = null;
        this.bridgeEngineInfo = null;
        this.scopeId = scopeId;
        this.configJson = GSON.toJson(config);
    }

    /**
     * 跨 .so 桥构造：接受 memory AAR 的记忆门面（任何暴露无参
     * {@code public String nativeEngineInfo()} 的对象）。传入旧主线门面时自动
     * 走 {@link #ReActAgentMemoryRail(LongTermMemory, String, Map)} 等价的
     * nativeHandle 路径；两者都不匹配时构造期即抛出 IllegalArgumentException。
     */
    public ReActAgentMemoryRail(Object memory, String scopeId) {
        this(memory, scopeId, Map.of());
    }

    public ReActAgentMemoryRail(Object memory, String scopeId, Map<String, ?> config) {
        requireAssembly(memory, scopeId, config);
        if (memory instanceof LongTermMemory legacy) {
            this.memory = legacy;
            this.bridgeSource = null;
            this.bridgeEngineInfo = null;
        } else {
            this.memory = null;
            this.bridgeSource = memory;
            this.bridgeEngineInfo = resolveEngineInfo(memory);
        }
        this.scopeId = scopeId;
        this.configJson = GSON.toJson(config);
    }

    /** 返回构造时传入的记忆门面；桥接模式下为旧门面类型之外的 memory AAR 对象。 */
    public LongTermMemory getMemory() {
        return memory;
    }

    /** Attach this rail to a native-backed agent, retaining the returned identity. */
    @Override
    public void attach(String agentInstanceId) {
        if (agentInstanceId == null || agentInstanceId.isBlank()) {
            throw new IllegalArgumentException("Agent instance id is required");
        }
        String attachmentId = UUID.randomUUID().toString();
        Map<String, Object> result;
        synchronized (LOCK) {
            // Keep the id before crossing JNI so ReActAgent can compensate if the
            // native attach succeeds but returning or parsing its response fails.
            attachments.put(agentInstanceId, attachmentId);
            if (bridgeSource != null) {
                // 跨 .so 桥：持有 memory 对象的 monitor，保证「取 engineInfo 快照 →
                // JNI attach」与 close() 互斥（close 亦持有同一 monitor）——close 之后
                // requireOpen() 先抛异常，悬垂借用指针不可能越过此点到达 JNI。
                // engineInfo 每次重新取（不缓存指针），重复 attach 同样安全。
                synchronized (bridgeSource) {
                    String engineInfo = invokeEngineInfo(bridgeEngineInfo, bridgeSource);
                    result = checked(JniReActAgentMemoryRail.attachWithEnginePtr(
                            agentInstanceId, attachmentId, scopeId, engineInfo, configJson));
                }
            } else {
                synchronized (memory) {
                    result = checked(JniReActAgentMemoryRail.attach(
                            agentInstanceId, attachmentId, scopeId, memory.nativeHandle(), configJson));
                }
            }
        }
        Object attachment = result.get("attachment_id");
        if (!(attachment instanceof String) || !attachmentId.equals(attachment)) {
            throw new IllegalStateException("Native memory attachment did not return an identity");
        }
    }

    /** Detach only the native attachment created for this rail and agent pair. */
    @Override
    public void detach(String agentInstanceId) {
        synchronized (LOCK) {
            String attachmentId = attachments.get(agentInstanceId);
            if (attachmentId == null) return;
            checked(JniReActAgentMemoryRail.detach(agentInstanceId, attachmentId));
            attachments.remove(agentInstanceId, attachmentId);
        }
    }

    /** Wait until asynchronous writes submitted by this agent have completed. */
    public void waitForMemory(String agentInstanceId) {
        synchronized (LOCK) {
            requireAttached(agentInstanceId);
            checked(JniReActAgentMemoryRail.waitForMemory(agentInstanceId));
        }
    }

    private void requireAttached(String agentInstanceId) {
        if (agentInstanceId == null || !attachments.containsKey(agentInstanceId)) {
            throw new IllegalStateException("Memory rail is not attached to this agent");
        }
    }

    private static void requireAssembly(Object memory, String scopeId, Map<String, ?> config) {
        if (scopeId == null || scopeId.isBlank()) {
            throw new IllegalArgumentException("Memory scopeId is required");
        }
        if (config == null) throw new IllegalArgumentException("Memory config is required");
        if (memory == null) throw new IllegalArgumentException("LongTermMemory is required");
    }

    /**
     * 反射解析跨 .so 桥门面的 {@code nativeEngineInfo()}（构造期缓存一次）。
     * core AAR 与 memory AAR 各自独立分发，此处不引入编译期依赖；探测不到该
     * 方法即视为不支持的 memory 门面，构造期快速失败。
     */
    private static Method resolveEngineInfo(Object memory) {
        try {
            Method method = memory.getClass().getMethod("nativeEngineInfo");
            if (method.getParameterCount() != 0 || method.getReturnType() != String.class) {
                throw new NoSuchMethodException("nativeEngineInfo signature mismatch");
            }
            // 约定要求该方法是 public 的，getMethod 已能取到，无需 setAccessible。
            return method;
        } catch (NoSuchMethodException e) {
            throw new IllegalArgumentException(
                    "Memory bridge requires a LongTermMemory facade exposing"
                            + " public String nativeEngineInfo()", e);
        }
    }

    /** 反射调用 nativeEngineInfo()；门面抛出的状态异常（如 already closed）原样透传。 */
    private static String invokeEngineInfo(Method method, Object memory) {
        Object value;
        try {
            value = method.invoke(memory);
        } catch (InvocationTargetException e) {
            Throwable cause = e.getCause();
            if (cause instanceof RuntimeException runtime) throw runtime;
            if (cause instanceof Error error) throw error;
            throw new IllegalStateException("Memory engine info failed", cause);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException("Memory engine info is not accessible", e);
        }
        if (!(value instanceof String info)) {
            throw new IllegalStateException("Memory engine info did not return a string");
        }
        return info;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> checked(String json) {
        Map<String, Object> result;
         {
            result = GSON.fromJson(json, Map.class);
        } 
        if (result == null) throw new IllegalStateException("Missing native memory response");
        if ("error".equals(result.get("result_type"))) {
            throw new IllegalStateException(String.valueOf(result.get("message")));
        }
        return result;
    }
}
