package com.openjiuwen.core.duplexagent.sessionloop;

import com.google.gson.JsonObject;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.jni.JniSession;

import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.*;

import static com.openjiuwen.jni.JniSession.read;
import static java.util.concurrent.CompletableFuture.completedStage;

/** 把一次 Rust 端口调用还原为 SDK 的强类型回调。 */
final class SessionPorts implements JniSession.Port {
    private final Bindings ports;
    private final AgentRuntime diagnostics = Boolean.getBoolean("openjiuwen.session.trace") ? new AgentRuntime() : null;

    boolean tracing() { return diagnostics != null; }
    private final ConcurrentMap<Long,ContextPorts.Binding> contexts = new ConcurrentHashMap<>();

    SessionPorts(Bindings ports) {
        this.ports = ports;
        ports.hooks().bind(new Registry());
    }

    @Override public CompletionStage<?> call(long ticket, String op, JsonObject data) {
        var hooks = ports.hooks();
        BooleanSupplier live = () -> JniSession.live(ticket);
        return switch (op) {
            case "diagnostics" -> {
                diagnostics.observe(data);
                yield completedStage(null);
            }
            case "load" -> {
                long generation = data.get("generation").getAsLong();
                var context = ports.contextFactory().apply(read(data, "scope", Scope.class), generation);
                var binding = new ContextPorts.Binding(context);
                if (contexts.putIfAbsent(generation, binding) != null)
                    throw new IllegalStateException("duplicate context");
                yield context.load(data.get("minimum").getAsLong());
            }
            case "window", "process", "persist", "lookup" ->
                    contexts.get(data.get("generation").getAsLong()).call(op, data);
            case "close" -> {
                var binding = contexts.remove(data.get("generation").getAsLong());
                yield binding == null ? completedStage(null) : binding.close();
            }
            case "beforeInvoke" -> hooks.beforeInvoke(read(data, "scope", Scope.class),
                    data.get("generation").getAsLong(), read(data, "input", Input.class));
            case "afterInvoke" -> hooks.afterInvoke(read(data, "scope", Scope.class),
                    data.get("generation").getAsLong(), read(data, "input", Input.class), read(data, "receipt", Receipt.class));
            case "modelException" -> hooks.onModelException(round(data), data.get("attempt").getAsInt(), text(data, "reason"));
            case "beforeRound" -> hooks.beforeRound(view(data), read(data, "budget", Duration.class), live);
            case "beforeModel" -> hooks.beforeModelCall(round(data), live);
            case "afterModel" -> hooks.afterModelCall(round(data), read(data, "answer", Answer.class),
                    text(data, "prefix"), live);
            case "afterRound" -> {
                var end = data.getAsJsonObject("completion");
                yield hooks.afterRound(round(data), read(data, "answer", Answer.class), text(end, "kind"),
                        text(end, "prefix"), text(end, "winner"), text(end, "commit"), end.get("revision").getAsLong(), live);
            }
            case "failure" -> hooks.failure(view(data), List.of(read(data, "input", Message[].class)), text(data, "reason"));
            case "match" -> ports.matchers().get(text(data, "name")).match(round(data));
            case "generate" -> JniSession.track(ticket, ports.model().generate(round(data), new Frames(ticket)));
            case "send" -> ports.output().send(view(data), data.get("seq").getAsLong(), text(data, "text"));
            case "seal" -> ports.output().seal(view(data), data.get("cursor").getAsLong(), text(data, "completion"));
            case "end" -> ports.output().end(view(data), text(data, "reason"));
            case "reply" -> ports.replies().orElseThrow().reply(read(data, "reply", Reply.class));
            default -> tool(ticket, op, data, live);
        };
    }

    private CompletionStage<?> tool(long ticket, String op, JsonObject data, BooleanSupplier live) {
        var tools = Objects.requireNonNull(ports.executors().get(text(data, "name")));
        if ("catalog".equals(op)) return tools.refresh(text(data, "tenant"), text(data, "source"));
        if ("accepted".equals(op)) {
            tools.completionObserver().ifPresent(observer -> observer.accepted(text(data, "group"), text(data, "call"),
                    data.get("attempt").getAsInt(), data.get("version").getAsLong()));
            return completedStage(null);
        }
        var execution = read(data, "execution", Execution.class);
        return switch (op) {
            case "beforeTool" -> {
                var local = new AtomicReference<Report>();
                yield tools.beforeToolCall(execution, live, local::set).thenApply(call ->
                        local.get() == null ? Map.of("call", call) : Map.of("local", local.get()));
            }
            case "execute" -> JniSession.track(ticket, tools.execute(execution, new Reports(ticket)));
            case "toolException" -> tools.onToolException(execution, read(data, "evidence", SendEvidence.class),
                    text(data, "reason"));
            case "afterTool" -> {
                var effects = new LinkedHashMap<String,String>();
                yield tools.afterToolCall(execution, read(data, "fact", Report.class), live, effects::putAll)
                        .thenApply(report -> Map.of("report", report, "effects", effects));
            }
            case "confirm" -> {
                var effects = new LinkedHashMap<String,String>();
                data.getAsJsonObject("effects").entrySet().forEach(e -> effects.put(e.getKey(), e.getValue().getAsString()));
                tools.confirm(execution, text(data, "delivery"), data.get("version").getAsLong(), effects);
                yield completedStage(null);
            }
            default -> throw new IllegalArgumentException(op);
        };
    }

    private static final class Reports extends JniSession.Resource implements BoundCall {
        Reports(long ticket) { super(JniSession.create("reports", null, ticket)); }

        @Override public Receipt report(Report report) {
            return sync("report", report, Receipt.class);
        }
    }

    private static String text(JsonObject data, String key) { return data.get(key).getAsString(); }
    private static RoundInput round(JsonObject data) { return read(data, "round", RoundInput.class); }
    private static View view(JsonObject data) { return read(data, "view", View.class); }

    private record Frames(long ticket) implements FrameSink {
        @Override public Receipt accept(Frame frame) {
            return JniSession.sync(ticket, "frame", frame, Receipt.class);
        }

        @Override public Receipt fail(String reason, boolean retryable) {
            return JniSession.sync(ticket, "fail", Map.of("reason", reason, "retryable", retryable), Receipt.class);
        }
    }

    // 规则与补丁是宿主自定义对象，留在 JVM；每次合并前向 Rust 重新确认执行权。
    private static final class Registry implements Chains {
        @Override public <R,T,P> BiFunction<T,BooleanSupplier,CompletionStage<T>> chain(
                List<R> rules, Predicate<R> subscribed, Function<R,String> id, ToIntFunction<R> priority,
                BiFunction<R,T,CompletionStage<P>> invoke, Merge<R,T,P> merge, Predicate<T> stop) {
            var ordered = rules.stream().filter(subscribed)
                    .sorted(Comparator.comparingInt(priority).reversed()).toList();
            var names = new HashSet<String>();
            var instances = Collections.newSetFromMap(new IdentityHashMap<R,Boolean>());
            for (R rule : ordered) {
                String name = id.apply(rule);
                if (name.isBlank() || !names.add(name) || !instances.add(rule))
                    throw new IllegalArgumentException("duplicate or blank rail " + name);
            }
            return (initial, active) -> {
                CompletionStage<T> result = CompletableFuture.completedStage(initial);
                for (R rule : ordered) {
                    result = result.thenCompose(value -> {
                        check(active);
                        if (stop.test(value)) return CompletableFuture.completedStage(value);
                        return invoke.apply(rule,value).thenApply(patch -> {
                            check(active);
                            return Objects.requireNonNull(merge.apply(rule,value,Objects.requireNonNull(patch)));
                        });
                    });
                }
                return result;
            };
        }
    }

    private static void check(BooleanSupplier active) {
        if (!active.getAsBoolean()) throw new CancellationException("rail authority expired");
    }
}
