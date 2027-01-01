package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.JsonObject;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.SendEvidence;
import com.openjiuwen.jni.JniSession;

import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

import static java.util.concurrent.CompletableFuture.completedStage;

/** Java HTTP 钩子和自定义 RPC 传输均可接入同一 Rust 协议层。 */
final class NativeWire extends JniSession.Resource implements RpcTransport {
    record Error(String message, SendEvidence evidence, boolean retryable, String payloadJson,
                 int httpStatus, boolean peerResponded, Failure.Kind kind) {}
    record Decoded(List<String> frames, Error error) {}
    record Response(String header, Error error) {}

    NativeWire(String kind, JniSession.Port host, Object options) {
        super(JniSession.create(kind, host, options));
    }

    NativeWire(String kind, JniSession.Port host, Object options, NativeWire parent) {
        super(JniSession.create(kind, host, options, parent));
    }

    long key() { return id(); }

    <T> T catalog(String operation, Object params, Class<T> response) throws Exception {
        return await(request(operation, params, response));
    }

    static NativeWire of(RpcTransport transport) {
        Objects.requireNonNull(transport);
        if (transport instanceof NativeWire wire) return wire;
        return new NativeWire("customWire", (ticket, op, data) -> {
            Request request = JniSession.read(data, "request", Request.class);
            try {
                var header = transport.exchange(request,
                        result -> JniSession.sync(ticket, "rpcResult", result, Void.class),
                        () -> JniSession.sync(ticket, "rpcSent", null, Void.class));
                return completedStage(new Response(header.orElse(null), null));
            } catch (Exception error) {
                return completedStage(new Response(null, Failure.local(error, SendEvidence.UNKNOWN).details()));
            }
        }, null);
    }

    static <W,R> NativeWire bind(String kind, Class<W> type, Function<W,R> adapt,
                                  Function<R,RpcHttpResponse> execute, BiFunction<R,RpcCallbacks,Runnable> open) {
        return new NativeWire(kind, (ticket, op, data) -> {
            var request = adapt.apply(JniSession.read(data, "request", type));
            if ("httpExecute".equals(op)) {
                try {
                    return completedStage(execute.apply(request));
                } catch (RuntimeException error) {
                    return completedStage(new Response(null, Failure.local(error, SendEvidence.UNKNOWN).details()));
                }
            }
            var callbacks = new RpcCallbacks(
                    chunk -> JniSession.sync(ticket, "httpData", chunk, Void.class),
                    error -> JniSession.sync(ticket, "httpError",
                            Failure.classify(error, SendEvidence.UNKNOWN).details(), Void.class),
                    () -> JniSession.sync(ticket, "httpComplete", null, Void.class));
            try {
                var cancel = open.apply(request, callbacks);
                JniSession.onCancel(ticket, reason -> cancel.run());
            } catch (RuntimeException error) {
                callbacks.error().accept(error);
            }
            return completedStage(null);
        }, null);
    }

    static <T> T await(CompletableFuture<T> future) throws Exception {
        try {
            return future.get();
        } catch (ExecutionException failure) {
            if (failure.getCause() instanceof Exception error) throw error;
            throw failure;
        }
    }

    @Override public Optional<String> exchange(Request request, Consumer<String> result, Runnable sent) throws Exception {
        var value = await(request("exchange", request, (ticket, op, args) -> {
            if ("sent".equals(op)) sent.run();
            else result.accept(args.get("frame").getAsString());
            return completedStage(null);
        }, Response.class));
        if (value.error() != null) throw new Failure(value.error());
        return Optional.ofNullable(value.header());
    }
}
