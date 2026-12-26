package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.jni.JniSession;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.SendEvidence;
import java.io.*;
import java.net.*;
import java.time.Duration;
import java.util.*;
import java.util.function.Consumer;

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
        final boolean peerResponded;
        public Failure(String message,SendEvidence evidence,boolean retryable) {
            this(message,evidence,retryable,null,0,false);
        }
        private Failure(String message,SendEvidence evidence,boolean retryable,String payloadJson,int httpStatus,
                        boolean peerResponded) {
            super(message);
            this.httpStatus=httpStatus;
            this.peerResponded=peerResponded;
            this.payloadJson=payloadJson;
            this.evidence=evidence;
            this.retryable=retryable;
        }
        Failure(NativeWire.Error error) {
            this(error.message(), error.evidence(), error.retryable(), error.payloadJson(),
                    error.httpStatus(), error.peerResponded());
        }

        NativeWire.Error details() {
            return new NativeWire.Error(getMessage(), evidence, retryable, payloadJson, httpStatus, peerResponded);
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
