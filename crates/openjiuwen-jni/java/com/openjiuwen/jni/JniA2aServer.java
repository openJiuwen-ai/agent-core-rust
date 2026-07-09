package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.extensions.a2a.server.A2aAgentHandler;
import com.openjiuwen.extensions.a2a.server.A2aRequestContext;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.NoSuchElementException;

/**
 * JNI-backed A2A <b>server</b> - bridges to the Rust
 * {@code extension::a2a::server} (a2a-server-lf / axum JSON-RPC) via native
 * methods on {@code com.openjiuwen.jni}.
 *
 * <p>This is the Rust-backed replacement for the old sdk-based
 * {@code OpenJiuwenA2aServer} assembly. Java now holds only the
 * {@link A2aAgentHandler} (the agent's invoke/stream/cancel logic); all A2A
 * wire protocol - AgentCard publishing, JSON-RPC routing, SSE/streaming
 * framing, task store, artifact {@code _chunk}/{@code _result} convention -
 * lives in Rust.
 *
 * <p>Lifecycle:
 * <pre>
 *   OpenJiuwenA2aServer server = OpenJiuwenA2aServer.builder(handler)
 *       .host("127.0.0.1").port(9998)
 *       .endpoint("http://127.0.0.1:9998/a2a/jsonrpc/")
 *       .build();
 *   server.start();   // returns once the axum listener is bound
 *   ...
 *   server.stop();    // graceful shutdown (drains in-flight requests)
 * </pre>
 *
 * <h2>Rust -&gt; Java callback bridge</h2>
 *
 * The Rust {@code JavaExecutor} (impl {@code AgentExecutor}) calls back into
 * the JVM via the <b>static</b> bridge methods on this class:
 * <ul>
 *   <li>{@link #dispatchStream(Object, String, String, String, String)} -
 *       invokes {@code handler.stream(inputs, ctx)} and wraps the
 *       {@code Iterator<Map<String,Object>>} as an {@code Iterator<String>}
 *       where each element is JSON {@code {"output":"..."}} (or
 *       {@code {"__error__":"msg"}} if the handler threw).</li>
 *   <li>{@link #dispatchCancel(Object, String)} - invokes
 *       {@code handler.cancel(taskId)}.</li>
 * </ul>
 * These run on a Rust {@code spawn_blocking} thread that has permanently
 * attached to the JVM, so {@code JNIEnv} calls are safe.
 *
 * <p>Chunk convention mirrors nav/pc: intermediate {@code response_chunk}
 * artifacts (append=true) + terminal {@code response_result} (accumulated
 * text) + {@code Task(Completed)}, all emitted from Rust. The Java handler
 * only needs to yield {@code {"output":"..."}} maps.
 */
public class JniA2aServer {

    private static final Logger log = LoggerFactory.getLogger(JniA2aServer.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    static {
        NativeLibLoader.load();
    }

    private long handle;
    private final A2aAgentHandler handler;
    private final String cardJson;
    private final String host;
    private final int port;

    public JniA2aServer(A2aAgentHandler handler, String cardJson, String host, int port) {
        this.handler = handler;
        this.cardJson = cardJson;
        this.host = host;
        this.port = port;
    }

    // --- native methods (registered by Rust JNI_OnLoad) ---

    private native long nativeServe(String cardJson, Object handler, String host, int port);
    private native void nativeShutdown(long handle);

    // --- lifecycle ---

    /** Bind the axum listener and start serving. Returns once bound. */
    public synchronized void start() {
        if (handle != 0) {
            log.warn("JniA2aServer already started (handle={})", handle);
            return;
        }
        this.handle = nativeServe(cardJson, handler, host, port);
        if (this.handle == 0) {
            throw new RuntimeException("JniA2aServer.nativeServe returned 0 (card parse / bind failed in Rust)");
        }
        log.info("JniA2aServer started: host={} port={} handle={}", host, port, handle);
    }

    /** Graceful shutdown - drains in-flight requests then stops. Idempotent. */
    public synchronized void stop() {
        if (handle != 0) {
            long h = handle;
            handle = 0;
            nativeShutdown(h);
            log.info("JniA2aServer stopped: handle={}", h);
        }
    }

    /** The Rust server handle (0 when not started / already stopped). */
    public synchronized long getHandle() {
        return handle;
    }

    // --- Rust -> Java callback bridge (called via JNI call_static_method) ---

    /**
     * Bridge invoked by Rust {@code JavaExecutor::execute}: call
     * {@code handler.stream(inputs, ctx)} and return an {@code Iterator<String>}
     * where each element is JSON {@code {"output":"<text>"}}.
     *
     * <p>If {@code handler.stream} throws, returns a single-element iterator
     * yielding {@code {"__error__":"<msg>"}} so Rust can emit
     * {@code Task(Failed)}.
     *
     * @param handlerRef   the {@link A2aAgentHandler} (passed as Object from Rust)
     * @param inputsJson   {@code {"query":"...","conversation_id":"...","task_id":"..."}}
     * @param taskId       A2A task id
     * @param sessionId    A2A context/session id
     * @param metadataJson JSON metadata (may be {@code null} / "null")
     * @return iterator of JSON chunk strings
     */
    @SuppressWarnings("unchecked")
    public static Iterator<String> dispatchStream(
            Object handlerRef, String inputsJson, String taskId, String sessionId, String metadataJson) {
        A2aAgentHandler handler = (A2aAgentHandler) handlerRef;
        Map<String, Object> inputs;
        try {
            inputs = parseInputs(inputsJson);
        } catch (Exception e) {
            log.error("dispatchStream: parse inputs failed", e);
            return errorIterator("parse inputs failed: " + e.getMessage());
        }
        Map<String, Object> metadata = parseMetadata(metadataJson);
        A2aRequestContext ctx = A2aRequestContext.builder()
                .taskId(taskId)
                .sessionId(sessionId)
                .metadata(metadata)
                .build();
        Iterator<Map<String, Object>> stream;
        try {
            stream = handler.stream(inputs, ctx);
        } catch (Exception e) {
            log.error("dispatchStream: handler.stream threw (taskId={})", taskId, e);
            return errorIterator("handler.stream failed: " + e.getMessage());
        }
        if (stream == null) {
            return errorIterator("handler.stream returned null");
        }
        return new JsonChunkIterator(stream);
    }

    /**
     * Bridge invoked by Rust {@code JavaExecutor::cancel}: best-effort call
     * {@code handler.cancel(taskId)}. Exceptions are logged and swallowed
     * (Rust emits {@code Task(Canceled)} regardless).
     */
    public static void dispatchCancel(Object handlerRef, String taskId) {
        try {
            ((A2aAgentHandler) handlerRef).cancel(taskId);
        } catch (Exception e) {
            log.warn("dispatchCancel: handler.cancel threw (taskId={}): {}", taskId, e.toString());
        }
    }

    // --- helpers ---

    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseInputs(String inputsJson) throws Exception {
        if (inputsJson == null || inputsJson.isBlank()) {
            return new LinkedHashMap<>();
        }
        Object parsed = MAPPER.readValue(inputsJson, Object.class);
        if (parsed instanceof Map) {
            return (Map<String, Object>) parsed;
        }
        return new LinkedHashMap<>();
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseMetadata(String metadataJson) {
        if (metadataJson == null || "null".equals(metadataJson) || metadataJson.isBlank()) {
            return Map.of();
        }
        try {
            Object parsed = MAPPER.readValue(metadataJson, Object.class);
            if (parsed instanceof Map) {
                return (Map<String, Object>) parsed;
            }
        } catch (Exception e) {
            log.debug("parseMetadata: ignored unparseable metadata '{}'", metadataJson);
        }
        return Map.of();
    }

    private static Iterator<String> errorIterator(String msg) {
        String json;
        try {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("__error__", msg);
            json = MAPPER.writeValueAsString(m);
        } catch (Exception e) {
            json = "{\"__error__\":\"serialize error failed\"}";
        }
        return new SingletonIterator(json);
    }

    /**
     * Adapts {@code Iterator<Map<String,Object>>} from the handler to an
     * {@code Iterator<String>} of JSON chunks for Rust. Each chunk's
     * {@code "output"} (or {@code "response"}) text is extracted; everything
     * else is dropped (Rust re-accumulates and applies the
     * {@code response_chunk}/{@code response_result} convention itself).
     */
    private static final class JsonChunkIterator implements Iterator<String> {
        private final Iterator<Map<String, Object>> delegate;

        JsonChunkIterator(Iterator<Map<String, Object>> delegate) {
            this.delegate = delegate;
        }

        @Override
        public boolean hasNext() {
            return delegate.hasNext();
        }

        @Override
        public String next() {
            if (!delegate.hasNext()) {
                throw new NoSuchElementException();
            }
            Map<String, Object> chunk = delegate.next();
            Object output = chunk != null ? chunk.get("output") : null;
            if (output == null && chunk != null) {
                output = chunk.get("response");
            }
            String text = output == null ? "" : String.valueOf(output);
            try {
                Map<String, Object> m = new LinkedHashMap<>();
                m.put("output", text);
                return MAPPER.writeValueAsString(m);
            } catch (Exception e) {
                return "{\"output\":\"\"}";
            }
        }
    }

    /** Single-element iterator for error/edge cases. */
    private static final class SingletonIterator implements Iterator<String> {
        private boolean consumed = false;
        private final String value;

        SingletonIterator(String value) {
            this.value = value;
        }

        @Override
        public boolean hasNext() {
            return !consumed;
        }

        @Override
        public String next() {
            if (consumed) {
                throw new NoSuchElementException();
            }
            consumed = true;
            return value;
        }
    }
}
