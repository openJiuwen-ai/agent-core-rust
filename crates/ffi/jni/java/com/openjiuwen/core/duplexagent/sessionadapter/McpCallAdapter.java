package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.*;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;

import java.net.URI;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

/** 将 Java 的路由、凭证和回执回调交给 Rust 的 MCP 工具适配器。 */
public final class McpCallAdapter implements Tools {
    public static final long DEFAULT_TASK_TTL_MS = 90_000L;

    /** 绑定本次尝试的替代停止命令。控制回执不代替原任务的最终结果。 */
    public record Stop(URI address,Map<String,String> headers,String name,String argumentsJson,
                       Function<String,Optional<Boolean>> accepted) {
        public Stop(URI address,Map<String,String> headers,String name,String argumentsJson) {
            this(address,headers,name,argumentsJson,ignored -> Optional.empty());
        }
        public Stop {
            Objects.requireNonNull(address);
            Objects.requireNonNull(accepted);
            headers=Map.copyOf(headers);
            if (name.isBlank() || !JsonParser.parseString(argumentsJson).isJsonObject())
                throw new IllegalArgumentException("invalid MCP stop command");
        }
    }

    public record Route(URI address,Map<String,String> headers,String sessionJson,
                        String name,boolean task,String workingText,Optional<Stop> stop,String statelessVersion,
                        String metadataJson,long taskTtlMs) {
        public Route {
            headers=Map.copyOf(headers);
            Objects.requireNonNull(stop);
            Objects.requireNonNull(statelessVersion);
            if (taskTtlMs<=0 || !JsonParser.parseString(metadataJson).isJsonObject())
                throw new IllegalArgumentException("invalid MCP request options");
        }
        public Route(URI address,Map<String,String> headers,String sessionJson,String name,boolean task,String workingText,
                     Optional<Stop> stop,String statelessVersion) {
            this(address,headers,sessionJson,name,task,workingText,stop,statelessVersion,"{}",DEFAULT_TASK_TTL_MS);
        }
        public Route(URI address,Map<String,String> headers,String sessionJson,String name,boolean task,String workingText,
                     Optional<Stop> stop) {
            this(address,headers,sessionJson,name,task,workingText,stop,"");
        }
        public Route(URI address,Map<String,String> headers,String sessionJson,String name,boolean task,String workingText) {
            this(address,headers,sessionJson,name,task,workingText,Optional.empty());
        }
    }
    public record Discovery(String toolsJson,String statelessVersion) {
        public List<McpToolDescriptor> tools() {
            var tools=new ArrayList<McpToolDescriptor>();
            for (var item:JsonParser.parseString(toolsJson).getAsJsonArray())
                tools.add(McpToolDescriptor.parse(item.toString()));
            return List.copyOf(tools);
        }
    }


    /** 停止端点的动态鉴权。发送时取得请求头，明确收到 401 后最多刷新一次。 */
    public record ControlAuth(Supplier<Map<String,String>> headers, BooleanSupplier invalidate) {
        public ControlAuth {
            Objects.requireNonNull(headers);
            Objects.requireNonNull(invalidate);
        }
    }

    private final Function<Route,ControlAuth> controlAuth;
    private final McpTaskStatusMessagePolicy statusMessages;
    private final Map<String,Policy> policies;
    private final Function<Execution,Route> resolver;
    private final Executor workers;
    private final NativeWire wire;

    public McpCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver,
                          RpcTransport transport, Executor workers) {
        this(policies, resolver, transport, workers, McpTaskStatusMessagePolicy.defaults());
    }

    /** 为该客户端独立配置 working 进度消息策略。 */
    public McpCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver,
                          RpcTransport transport, Executor workers, McpTaskStatusMessagePolicy statusMessages) {
        this(policies, resolver, transport, workers, statusMessages, null);
    }

    /** 停止请求可按路由另选鉴权，刷新次数和凭证与原业务调用隔离。 */
    public McpCallAdapter(Map<String,Policy> policies, Function<Execution,Route> resolver,
                          RpcTransport transport, Executor workers, McpTaskStatusMessagePolicy statusMessages,
                          Function<Route,ControlAuth> controlAuth) {
        this.statusMessages = Objects.requireNonNull(statusMessages);
        this.controlAuth = controlAuth;
        this.policies = Map.copyOf(policies);
        this.resolver = resolver;
        this.wire = NativeWire.of(transport);
        this.workers = workers;
    }

    NativeWire wire() { return wire; }

    public static boolean usesTasks(Map<String,?> tool, boolean preference) {
        return JniSession.sync(0, "usesTasks", Map.of("tool", tool, "preference", preference), Boolean.class);
    }

    public static long taskTtl(Map<String,?> params, String service) {
        try {
            return JniSession.sync(0, "taskTtl", params, Long.class);
        } catch (IllegalArgumentException error) {
            throw new IllegalArgumentException("invalid task_ttl_ms for " + service, error);
        }
    }

    public static RpcTransport authenticated(RpcTransport wire, URI endpoint,
            Function<Map<String,String>,Map<String,String>> renew) {
        var base = NativeWire.of(wire);
        return new NativeWire("auth", (ticket, op, data) -> {
            var headers = new TreeMap<String,String>(String.CASE_INSENSITIVE_ORDER);
            data.getAsJsonObject("headers").entrySet().forEach(e -> headers.put(e.getKey(), e.getValue().getAsString()));
            return CompletableFuture.completedStage(renew.apply(Collections.unmodifiableMap(headers)));
        }, Map.of("wire", base.key(), "address", endpoint), base);
    }

    public static RpcTransport authenticated(RpcTransport wire,URI endpoint,BooleanSupplier invalidate,
                                             Supplier<Map<String,String>> headers) {
        return authenticated(wire,endpoint,rejected -> {
            boolean invalidated=invalidate.getAsBoolean();
            var next=headers.get();
            if (next==null || next.isEmpty()) return Map.of();
            var renewed=new TreeMap<String,String>(String.CASE_INSENSITIVE_ORDER);
            renewed.putAll(next);
            String token=renewed.get("Authorization");
            if (!invalidated && (token==null || token.isBlank() || token.equals(rejected.get("Authorization"))))
                return Map.of();
            return renewed;
        });
    }


    public static RpcTransport bounded(RpcTransport wire, Duration limit) {
        if (limit.isZero()) return wire;
        if (limit.isNegative()) throw new IllegalArgumentException("negative request timeout");
        var base = NativeWire.of(wire);
        return new NativeWire("bounded", null, Map.of("wire", base.key(), "limit", limit), base);
    }

    public static RpcTransport.Request versionRequest(URI uri, Map<String,String> headers, Duration remaining) {
        return new RpcTransport.Request(uri, headers, "tools/version", "{}", remaining,
                RpcTransport.Kind.GET, Optional.empty());
    }

    // 仅投影允许记录的字段，避免把认证、会话内容和实参写入跟踪信息。
    static JsonObject observation(Execution execution, RpcTransport.Request request, String stage) {
        var row = new JsonObject();
        row.addProperty("stage", stage);
        row.addProperty("method", request.method());
        row.addProperty("remainingMs", request.remaining().toMillis());
        row.addProperty("sessionId", execution.scope().sessionId());
        row.addProperty("groupId", execution.groupId());
        row.addProperty("callId", execution.call().callId());
        row.addProperty("name", execution.call().name());
        row.addProperty("attempt", execution.attempt());
        row.addProperty("at", System.nanoTime());
        if ("tools/call".equals(request.method())) {
            var name = JsonParser.parseString(request.paramsJson()).getAsJsonObject().get("name");
            row.addProperty("command", name != null && name.isJsonPrimitive() ? name.getAsString() : "");
            row.addProperty("control", (execution.operationKey() + "/stop").equals(request.headers().get("Idempotency-Key")));
        }
        return row;
    }

    public Discovery discover(URI uri, Map<String,String> headers, String metaJson, Duration remaining) throws Exception {
        return wire.catalog("discover", Map.of("address", uri, "headers", headers,
                "metadata", JsonParser.parseString(metaJson), "remaining", remaining), Discovery.class);
    }

    @Override public CompletionStage<Map<String,Policy>> refresh(String tenant, String source) {
        return CompletableFuture.completedStage(policies);
    }

    @Override public CompletionStage<Call> beforeToolCall(Execution request) {
        return CompletableFuture.completedStage(request.call());
    }

    @Override public Handle execute(Execution request, BoundCall channel) {
        return execute(request, channel, policies.get(request.call().name()));
    }

    public Handle execute(Execution request, BoundCall channel, Policy policy) {
        return new ProtocolCall(workers, () -> {
            var route = resolver.apply(request);
            var data = new LinkedHashMap<String,Object>();
            data.put("address", route.address());
            data.put("headers", route.headers());
            data.put("session", JsonParser.parseString(route.sessionJson()));
            data.put("name", route.name());
            data.put("task", route.task());
            data.put("workingText", route.workingText());
            data.put("statelessVersion", route.statelessVersion());
            data.put("metadata", JsonParser.parseString(route.metadataJson()));
            data.put("taskTtlMs", route.taskTtlMs());
            route.stop().ifPresent(stop -> data.put("stop", Map.of("address", stop.address(),
                    "headers", stop.headers(), "name", stop.name(), "arguments", JsonParser.parseString(stop.argumentsJson()))));
            ControlAuth auth = controlAuth == null ? null : Objects.requireNonNull(controlAuth.apply(route));
            var tokens = List.of(statusMessages.queued(), statusMessages.activeRunning(), statusMessages.activeResumed());
            return JniSession.create("mcpAttempt", (ticket, op, args) -> callback(op, args, route, auth, channel),
                    Map.of("wire", wire.key(), "execution", request, "policy", Optional.ofNullable(policy),
                            "route", data, "tracing", ProtocolAttempt.TRACE, "statusTokens", tokens,
                            "customTokens", statusMessages != McpTaskStatusMessagePolicy.defaults(),
                            "controlAuth", auth != null), wire);
        });
    }

    private CompletionStage<?> callback(String op, JsonObject args, Route route, ControlAuth auth, BoundCall channel) {
        if ("rpcTrace".equals(op)) return ProtocolAttempt.observe(args);
        Object result = switch (op) {
            case "acceptStop" -> route.stop().orElseThrow().accepted().apply(args.get("result").getAsString());
            case "statusToken" -> statusMessages.tokenExtractor().apply(args.get("message").getAsString());
            case "controlHeaders" -> auth.headers().get();
            case "invalidateControl" -> auth.invalidate().getAsBoolean();
            case "report" -> channel.report(JniSession.read(args, "report", Report.class));
            default -> throw new IllegalArgumentException("unknown MCP callback");
        };
        return CompletableFuture.completedStage(result);
    }
}
