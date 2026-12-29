package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.*;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;

import java.net.URI;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

import static java.util.concurrent.CompletableFuture.completedStage;

/** 双工工具端口。和普通委派共用同一 Rust RemoteAgent。 */
public final class A2aCallAdapter implements Tools {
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
            RemoteMessage.validateMetadata(metadataJson);
        }
        public Route(String remote,URI address,Map<String,String> headers,String sessionJson,String query) {
            this(remote,address,headers,sessionJson,query,"{}",Optional.empty());
        }
    }

    private final Map<String,Policy> policies;
    private final Function<Execution,Route> resolver;
    private final RemoteAgent remote;

    public A2aCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver,
                          RpcTransport transport, Executor workers) {
        this(policies, resolver, transport, workers, ignored -> {});
    }

    public A2aCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver,
                          RpcTransport transport, Executor workers, Consumer<String> releaseGroup) {
        this(policies, resolver, new RemoteAgent(transport, workers, releaseGroup));
    }

    /** 普通调用和双工工具可显式共用同一个远端客户端。 */
    public A2aCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver, RemoteAgent remote) {
        this.policies = Map.copyOf(policies);
        this.resolver = Objects.requireNonNull(resolver);
        this.remote = Objects.requireNonNull(remote);
    }

    @Override public CompletionStage<Map<String,Policy>> refresh(String tenant, String source) {
        return completedStage(policies);
    }

    @Override public CompletionStage<Call> beforeToolCall(Execution request) {
        return completedStage(request.call());
    }

    public void release(Scope scope) {
        remote.release(scope);
    }

    @Override public Handle execute(Execution request, BoundCall channel) {
        return remote.execute(request, channel, () -> {
            var route = resolver.apply(request);
            return new RemoteMessage(route.remote(), route.address(), route.headers(), route.sessionJson(),
                    route.query(), route.metadataJson(), route.observer(), route.instances(), 0);
        });
    }
}
