package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.*;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;

import java.net.URI;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

import static java.util.concurrent.CompletableFuture.completedStage;

/** 每个适配器拥有独立的 Rust A2A 亲和表。 */
public final class A2aCallAdapter extends JniSession.Resource implements Tools {
    public static List<URI> instances(List<String> addresses, String serviceUrl) {
        if (addresses == null || addresses.isEmpty()) return List.of();
        var service = Optional.ofNullable(serviceUrl).filter(url -> URI.create(url).isAbsolute());
        return List.of(JniSession.sync(0, "instances", Map.of("addresses", addresses,
                "service", service), URI[].class));
    }

    public static URI rpc(String value) {
        // 宿主发现目录时可以只提供相对路径。实际委派仍需由 Rust 验证绝对地址。
        if (!URI.create(value).isAbsolute()) {
            String base = value.replaceFirst("/+$", "");
            return URI.create(base.endsWith("/jsonrpc") ? base : base + "/a2a/jsonrpc");
        }
        return JniSession.sync(0, "rpc", value, URI.class);
    }

    public record Route(String remote,URI address,Map<String,String> headers,String sessionJson,String query,
                        String metadataJson,Optional<Consumer<String>> observer,List<URI> instances) {
        public Route(String remote,URI address,Map<String,String> headers,String sessionJson,String query,
                     String metadataJson,Optional<Consumer<String>> observer) {
            this(remote,address,headers,sessionJson,query,metadataJson,observer,List.of());
        }
        public Route {
            instances=List.copyOf(instances);
            headers=Map.copyOf(headers);
            Objects.requireNonNull(observer);
            var parsed=JsonParser.parseString(metadataJson);
            if (!(parsed instanceof JsonObject fields) || !java.util.Collections.disjoint(fields.keySet(),
                    Set.of("session","callId","remainingMs","minRevision")))
                throw new IllegalArgumentException("reserved or invalid A2A metadata");
        }
        public Route(String remote,URI address,Map<String,String> headers,String sessionJson,String query) {
            this(remote,address,headers,sessionJson,query,"{}",Optional.empty());
        }
    }

    private final Map<String,Policy> policies;
    private final Function<Execution,Route> resolver;
    private final Executor workers;

    public A2aCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver,
                          RpcTransport transport, Executor workers) {
        this(policies, resolver, transport, workers, ignored -> {});
    }

    public A2aCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver,
                          RpcTransport transport, Executor workers, Consumer<String> releaseGroup) {
        super(create(NativeWire.of(transport), Objects.requireNonNull(releaseGroup)));
        this.policies = Map.copyOf(policies);
        this.resolver = Objects.requireNonNull(resolver);
        this.workers = Objects.requireNonNull(workers);
    }

    private static long create(NativeWire wire, Consumer<String> releaseGroup) {
        return JniSession.create("a2a", (ticket, op, args) -> {
            if ("rpcTrace".equals(op)) return ProtocolAttempt.observe(args);
            releaseGroup.accept(args.get("group").getAsString());
            return completedStage(null);
        }, Map.of("wire", wire.key(), "tracing", ProtocolAttempt.TRACE), wire);
    }

    @Override public CompletionStage<Map<String,Policy>> refresh(String tenant, String source) {
        return completedStage(policies);
    }

    @Override public CompletionStage<Call> beforeToolCall(Execution request) {
        return completedStage(request.call());
    }

    public void release(Scope scope) {
        sync("releaseScope", scope, Void.class);
    }

    @Override public Handle execute(Execution request, BoundCall channel) {
        return new ProtocolCall(workers, () -> {
            var route = resolver.apply(request);
            var data = Map.of("remote", route.remote(), "address", route.address(), "headers", route.headers(),
                    "session", JsonParser.parseString(route.sessionJson()), "query", route.query(),
                    "metadata", JsonParser.parseString(route.metadataJson()), "instances", route.instances(),
                    "observe", route.observer().isPresent());
            return JniSession.create("a2aAttempt", (ticket, op, args) -> {
                if ("observe".equals(op)) {
                    route.observer().ifPresent(handler -> handler.accept(args.get("frame").getAsString()));
                    return completedStage(null);
                }
                return completedStage(channel.report(JniSession.read(args, "report", Report.class)));
            }, Map.of("adapter", id(), "execution", request, "route", data), this);
        });
    }
}
