package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import java.util.LinkedHashMap;
import java.util.Map;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI-backed A2A server - bridges to the Rust axum A2A server
 * ({@code openjiuwen_core::extension::a2a::server::serve_with_shutdown}) via
 * native methods on {@code com.openjiuwen.jni}.
 *
 * <p>Stage B-1: replaces the SDK server transport ({@code JSONRPCHandler} /
 * {@code JsonRpcTransportWrapper}) with a Rust-native axum server started by
 * {@code nativeServe}. The executor on the Rust side
 * ({@code RustA2aExecutor}) resolves {@code agent_id} against the Rust agent
 * registry (controller first, then react) - the same path
 * {@code JniRunner.nativeRunAgent} uses - so agent execution already runs in
 * Rust without going back through Java.
 *
 * <p>JSON at the boundary:
 * <ul>
 *   <li>{@code nativeServe(agentCardJson, configJson)} -> {@code long handle} (0 on error)</li>
 *   <li>{@code nativeShutdown(handle)} -> {@code void}</li>
 * </ul>
 *
 * <p>{@code agentCardJson}: the local spec
 * {@code com.openjiuwen.extensions.a2a.spec.AgentCard} POJO serialized camelCase
 * (14 fields). {@code configJson}: {@code {"agent_id":"navi","host":"0.0.0.0",
 * "port":8083}}.
 *
 * <p>Lifecycle: {@link #shutdown()} (or JVM shutdown hook) sends the axum
 * graceful-shutdown signal and awaits the serve task's exit.
 */
public class JniA2aServer {

    private static final Logger log = LoggerFactory.getLogger(JniA2aServer.class);

    static {
        NativeLibLoader.load();
    }

    private static final ObjectMapper MAPPER = new ObjectMapper();

    // 服务端卡片构建只在 L2 / Full 注册，与客户端的 native 方法表分离。
    private static native String nativeBuildJsonRpcCard(String inputsJson);

    /**
     * 通过 Rust 服务端构建 SDK JSON-RPC {@code AgentCard} 的字段映射。
     * 输入支持 {@code name/description/version/jsonRpcUrl/inputModes/outputModes/skills/capabilities}；
     * Java 仅负责 JSON 传输，卡片构建规则由 Rust 维护。此桥接随服务端仅在 L2 / Full 提供。
     *
     * @param inputs 卡片字段，null 按空映射处理
     * @return 完整卡片字段；序列化、原生调用或反序列化失败时返回空映射
     */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> buildJsonRpcCard(Map<String, Object> inputs) {
        String inputsJson = serializeCardInputs(inputs);
        if (inputsJson == null) {
            return new LinkedHashMap<>();
        }
        String json;
         {
            json = nativeBuildJsonRpcCard(inputsJson);
        } 
        if (json == null || json.isEmpty()) {
            return new LinkedHashMap<>();
        }
        Map<String, Object> card = parseCard(json);
        return card != null ? card : new LinkedHashMap<>();
    }

    /**
     * 序列化卡片输入；失败时记录错误日志。
     *
     * @param inputs 卡片字段，null 按空映射处理
     * @return 序列化后的 JSON 文本；序列化失败返回 null
     */
    private static String serializeCardInputs(Map<String, Object> inputs) {
        try {
            return MAPPER.writeValueAsString(inputs == null ? Map.of() : inputs);
        } catch (JsonProcessingException e) {
            log.error("JniA2aServer.buildJsonRpcCard: serialize inputs failed: {}", e.toString());
            return null;
        }
    }

    /**
     * 解析 rust 返回的卡片 JSON。
     *
     * @param json rust 返回的 JSON 文本
     * @return 解析出的卡片字段映射；解析失败或结果不是对象时返回 null
     */
    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseCard(String json) {
        try {
            Object parsed = MAPPER.readValue(json.trim(), Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (JsonProcessingException e) {
            log.error("JniA2aServer.buildJsonRpcCard parse failed: {}", e.toString());
        }
        return null;
    }

    private final long handle;

    public JniA2aServer(String agentCardJson, String configJson) {
        this.handle = nativeServe(agentCardJson, configJson);
        if (this.handle == 0) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniA2aServer.nativeServe returned 0 (Rust setup failed - see Rust logs for " + "card/config parse or bind error)", null, null, java.util.Map.of());
        }
        log.info("JniA2aServer started: handle={}", handle);
    }

    // --- native methods (registered by Rust JNI_OnLoad) ---

    private native long nativeServe(String agentCardJson, String configJson);

    private native void nativeShutdown(long handle);

    // --- Chunk C: server transport dispatch over JNI (no axum) ---
    //
    // These mirror the Rust `a2a_native_handle_request` family
    // (`crates/ffi/jni/src/jni_a2a.rs`): dispatch a JSON-RPC body
    // against a cached `DefaultRequestHandler<RustA2aExecutor, InMemoryTaskStore>`
    // for the given agent id — the same dispatch the SDK's axum `jsonrpc_router`
    // does, but returned to Java as a wire envelope so a thin
    // `JsonRpcTransportWrapper.handleRequest` shell can frame it (unary JSON-RPC
    // response or an SSE stream of JSON-RPC responses).
    //
    // Envelope returned by `nativeHandleRequest`:
    //   - unary : {"kind":"unary","response":<JsonRpcResponse json>}
    //   - stream: {"kind":"stream","handle":<streamHandle>}
    //   - error : {"kind":"error","message":"..."}
    //
    // `nativeHandleRequestPollEvent(streamHandle, timeoutMs)` returns the next
    // stream event as a `JsonRpcResponse` json string (one SSE `data:` payload),
    // or null when the stream ended / timed out.
    private static native String nativeHandleRequest(
            String agentId, String body, String headersJson);

    private static native String nativeHandleRequestPollEvent(
            long streamHandle, long timeoutMs);

    private static native void nativeHandleRequestStop(long streamHandle);

    // Chunk F: swap the cached handler's task store to a Redis-backed one for
    // cross-pod task resume. Called by OpenJiuwenA2aServer when the demo injects
    // a RedisA2aTaskStore via builder.taskStore(...).
    private static native boolean nativeSetTaskStore(String agentId, String redisUrl);

    /**
     * Dispatch a JSON-RPC body to the Rust transport dispatch
     * ({@code openjiuwen_core::extension::a2a::json_rpc_dispatch::handle_jsonrpc_request})
     * over JNI. Returns a wire envelope the thin {@code JsonRpcTransportWrapper}
     * shell branches on:
     * {@code {"kind":"unary","response":<JsonRpcResponse>}} /
     * {@code {"kind":"stream","handle":<h>}} /
     * {@code {"kind":"error","message":...}}.
     *
     * <p>Static — the cached Rust {@code DefaultRequestHandler} is keyed by
     * {@code agentId}, so no instance is needed.
     */
    public static String handleRequest(String agentId, String body, String headersJson) {
        return nativeHandleRequest(agentId, body, headersJson);
    }

    /**
     * Pull the next {@code JsonRpcResponse} JSON (one SSE {@code data:} payload)
     * from a server-transport stream handle returned by {@link #handleRequest}.
     * Returns {@code null} when the stream ended / timed out.
     */
    public static String handleRequestPollEvent(long streamHandle, long timeoutMs) {
        return nativeHandleRequestPollEvent(streamHandle, timeoutMs);
    }

    /**
     * Abort a server-transport stream handle (drop the receiver + abort the
     * driver task). Safe to call with an unknown / already-stopped handle.
     */
    public static void handleRequestStop(long streamHandle) {
        nativeHandleRequestStop(streamHandle);
    }

    /**
     * Swap the cached Rust {@code DefaultRequestHandler} for {@code agentId} to
     * one backed by a {@code RedisA2aTaskStore} built from {@code redisUrl}
     * (enables cross-pod task resume). Returns {@code true} on success,
     * {@code false} on failure (the handler keeps the in-memory store; caller
     * should log and continue).
     */
    public static boolean setTaskStore(String agentId, String redisUrl) {
        return nativeSetTaskStore(agentId, redisUrl);
    }

    /** The Rust server handle (non-zero for a live server). */
    public long getHandle() {
        return handle;
    }

    /**
     * Stop the Rust axum server: signals graceful-shutdown (drains in-flight
     * requests) and awaits the serve task's exit. Idempotent.
     */
    public void shutdown() {
        if (handle != 0) {
            nativeShutdown(handle);
            log.info("JniA2aServer shutdown: handle={}", handle);
        }
    }
}
