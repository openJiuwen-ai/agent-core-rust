package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.jni.JniSession;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.SendEvidence;
import java.io.*;
import java.net.*;
import java.time.Duration;
import java.util.*;
import java.util.function.Consumer;
import java.util.concurrent.*;

/** 一次请求可返回多个 JSON-RPC 结果和指定响应头。传输层不重定向、不重放。 */
@FunctionalInterface
public interface RpcTransport {
    /**
     * 可选的宿主诊断监听器。打开 openjiuwen.session.trace 时通过 ServiceLoader 加载。
     * 在实际 RPC 调用前同步执行，不接收请求头、实参或回包正文。
     */
    @FunctionalInterface
    interface Observer {
        void beforeExchange(String sessionId, String tool, String method);
    }

    enum Kind { RPC, NOTIFICATION, GET }

    record Request(URI address, Map<String,String> headers, String method, String paramsJson, Duration remaining,
                   Kind kind, Optional<String> responseHeader) {
        public Request {
            headers=Map.copyOf(headers);
            Objects.requireNonNull(kind);
            Objects.requireNonNull(responseHeader);
        }
        public Request(URI address, Map<String,String> headers, String method, String paramsJson, Duration remaining) {
            this(address, headers, method, paramsJson, remaining, Kind.RPC, Optional.empty());
        }
        public Request withRemaining(Duration duration) {
            return new Request(address, headers, method, paramsJson, duration, kind, responseHeader);
        }
    }

    final class Failure extends IOException {
        final SendEvidence evidence;
        final boolean retryable;
        final String payloadJson;
        final int httpStatus;
        enum Kind { TRANSPORT_IO, PEER_REJECTION, TIMEOUT, CANCELLED, INTERRUPTED, PROTOCOL_ERROR, UNKNOWN, DELIVERY_FAILED }
        final Kind kind;

        public Failure(String message, SendEvidence evidence, boolean retryable) {
            this(message, evidence, retryable, null, 0, Kind.UNKNOWN);
        }

        private Failure(String message, SendEvidence evidence, boolean retryable, String payloadJson, int httpStatus,
                        Kind kind) {
            super(message);
            this.httpStatus = httpStatus;
            this.kind = kind;
            this.payloadJson = payloadJson;
            this.evidence = evidence;
            this.retryable = retryable;
        }

        Failure(NativeWire.Error error) {
            this(error.message(), error.evidence(), error.retryable(), error.payloadJson(),
                    error.httpStatus(), error.kind());
        }

        NativeWire.Error details() {
            return new NativeWire.Error(getMessage(), evidence, retryable, payloadJson, httpStatus,
                    kind == Kind.PEER_REJECTION, kind);
        }

        static Failure local(Exception error, SendEvidence evidence) {
            if (error instanceof InterruptedException) {
                Thread.currentThread().interrupt();
                return reason(Kind.INTERRUPTED, "INTERRUPTED", evidence, false);
            }
            return classify(error, evidence);
        }

        // 只解封已知包装异常。回调转发其他线程的中断时不修改当前线程。
        private static Throwable unwrap(Throwable error) {
            for (int depth = 0; depth < 8 && error != null && error.getCause() != null; depth++) {
                if (!(error instanceof CompletionException || error instanceof ExecutionException
                        || error.getClass() == IOException.class)) break;
                error = error.getCause();
            }
            return error;
        }

        static Failure classify(Throwable error, SendEvidence evidence) {
            Throwable cause = unwrap(error);
            return cause instanceof Failure failure ? failure : localFailure(cause, evidence);
        }

        private static Failure localFailure(Throwable cause, SendEvidence evidence) {
            if (cause instanceof InterruptedException) {
                return reason(Kind.INTERRUPTED, "TRANSPORT_INTERRUPTED", evidence, false);
            }
            if (cause instanceof CancellationException) {
                return reason(Kind.CANCELLED, "TRANSPORT_CANCELLED", evidence, false);
            }
            return transportFailure(cause, evidence);
        }

        private static Failure transportFailure(Throwable cause, SendEvidence evidence) {
            if (cause instanceof TimeoutException || cause instanceof SocketTimeoutException
                    || isHttpTimeout(cause)) {
                return reason(Kind.TIMEOUT, "Request timed out", evidence, true);
            }
            if (cause instanceof com.google.gson.JsonParseException) {
                return reason(Kind.PROTOCOL_ERROR, "PROTOCOL_ERROR", evidence, false);
            }
            return cause instanceof IOException ? reason(Kind.TRANSPORT_IO, "TRANSPORT_IO", evidence, true)
                    : reason(Kind.UNKNOWN, "UNKNOWN", evidence, false);
        }

        // Android 没有 java.net.http 模块，不能静态引用 JDK 的异常类。
        private static boolean isHttpTimeout(Throwable cause) {
            if (cause == null) return false;
            String name = cause.getClass().getName();
            return "java.net.http.HttpTimeoutException".equals(name)
                    || "java.net.http.HttpConnectTimeoutException".equals(name);
        }

        private static Failure reason(Kind kind, String reason, SendEvidence evidence, boolean retryable) {
            var body = new com.google.gson.JsonObject();
            body.addProperty("error", reason);
            return new Failure(reason, evidence, retryable, body.toString(), 0, kind);
        }
    }

    Optional<String> exchange(Request request, Consumer<String> result, Runnable sent) throws Exception;

    /** 由 Rust 为每个 RPC 分配请求编号，GET 无请求体。 */
    static String requestBody(Request request) {
        return JniSession.sync(0, "rpcBody", request, String.class);
    }

    static void checkStatus(int status) throws Failure {
        var error = JniSession.sync(0, "rpcStatus", status, NativeWire.Error.class);
        if (error != null) throw new Failure(error);
    }

    /** 接收完整 JSON 或 SSE，协议错误只携带可公开的错误证据。 */
    static void decode(String body, Consumer<String> result) throws Failure {
        if (body == null || body.isBlank()) return;
        var response = JniSession.sync(0, "rpcDecode", body, NativeWire.Decoded.class);
        response.frames().forEach(result);
        if (response.error() != null) throw new Failure(response.error());
    }

    /** 创建使用 Rust 默认 HTTP 客户端的传输。 */
    static RpcTransport http() {
        return new NativeWire("http", null, null);
    }
}
