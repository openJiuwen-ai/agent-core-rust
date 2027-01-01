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
    private final StageHooks stages;
    private final Set<String> metadataKeys;
    private final Map<String,String> executors;
    private final Map<String,StageTools> toolStages;
    private final AgentRuntime diagnostics = Boolean.getBoolean("openjiuwen.session.trace") ? new AgentRuntime() : null;

    boolean tracing() { return diagnostics != null; }
    private final ConcurrentMap<Long,ContextPorts.Binding> contexts = new ConcurrentHashMap<>();

    SessionPorts(Bindings ports) {
        this.ports = ports;
        ports.hooks().bind(new Registry());
        if (ports.hooks() instanceof StageHookProvider provider) {
            stages = Objects.requireNonNull(provider.stageHooks(), "stageHooks");
            metadataKeys = Set.copyOf(provider.metadataKeys());
            if (!metadataKeys.stream().allMatch(Input::editableAttribute))
                throw new IllegalArgumentException("reserved metadata key");
        } else {
            stages = null;
            metadataKeys = Set.of();
        }
        // 一个执行器可以注册多个来源。以对象身份合并，确保每次绑定和释放只发生一次。
        var names = new IdentityHashMap<Tools,String>();
        var aliases = new HashMap<String,String>();
        var resolved = new HashMap<String,StageTools>();
        ports.executors().forEach((name, tool) -> {
            String primary = names.computeIfAbsent(tool, key -> name);
            aliases.put(name, primary);
            if (primary.equals(name) && tool instanceof StageToolProvider provider) {
                resolved.put(primary, Objects.requireNonNull(provider.stageTools(), "stageTools"));
            }
        });
        executors = Map.copyOf(aliases);
        toolStages = Map.copyOf(resolved);
    }

    Set<String> metadataKeys() { return metadataKeys; }
    Map<String,String> executors() { return executors; }


    @Override public CompletionStage<?> call(long ticket, String op, JsonObject data) {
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
                yield binding.load(data.get("minimum").getAsLong());
            }
            case "window", "archive", "publish", "process", "persist", "lookup" ->
                    contexts.get(data.get("generation").getAsLong()).call(op, data, live);
            case "close" -> {
                var binding = contexts.remove(data.get("generation").getAsLong());
                yield binding == null ? completedStage(null) : binding.close();
            }
            case "beforeInvoke", "afterInvoke", "modelException", "beforeRound", "beforeModel",
                 "afterModel", "afterRound", "failure" ->
                    stages == null ? legacyHook(op, data, live) : stageHook(op, data, live);
            case "match" -> ports.matchers().get(text(data, "name")).match(round(data));
            case "generate" -> JniSession.track(ticket, ports.model().generate(round(data), new Frames(ticket)));
            case "send" -> ports.output().send(view(data), data.get("seq").getAsLong(), text(data, "text"));
            case "seal" -> ports.output().seal(view(data), data.get("cursor").getAsLong(), text(data, "completion"));
            case "end" -> ports.output().end(view(data), text(data, "reason"));
            case "reply" -> ports.replies().orElseThrow().reply(read(data, "reply", Reply.class));
            default -> tool(ticket, op, data, live);
        };
    }

    private CompletionStage<?> legacyHook(String op, JsonObject data, BooleanSupplier live) {
        var hooks = ports.hooks();
        return switch (op) {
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
            default -> throw new IllegalArgumentException(op);
        };
    }

    private static <P> HookContext<P> context(JsonObject data, Scope scope, long generation,
                                               BooleanSupplier live, P payload) {
        var metadata = new HashMap<String,String>();
        data.getAsJsonObject("metadata").entrySet().forEach(e -> metadata.put(e.getKey(), e.getValue().getAsString()));
        return new HookContext<>(scope, generation, metadata, live, payload);
    }

    private static <P> HookContext<P> context(JsonObject data, View view, BooleanSupplier live, P payload) {
        return context(data, view.scope(), view.generation(), live, payload);
    }

    private CompletionStage<?> stageHook(String op, JsonObject data, BooleanSupplier live) {
        return switch (op) {
            case "beforeInvoke", "afterInvoke" -> invokeHook(op, data, live);
            case "beforeRound" -> {
                var view = view(data);
                var start = new RoundStart(view, read(data, "budget", Duration.class));
                yield stages.beforeRound(context(data, view, live, start));
            }
            case "failure" -> {
                var view = view(data);
                var info = new FallbackInfo(view, List.of(read(data, "input", Message[].class)), text(data, "reason"));
                yield stages.failure(context(data, view, live, info));
            }
            default -> modelHook(op, data, live);
        };
    }

    private CompletionStage<?> invokeHook(String op, JsonObject data, BooleanSupplier live) {
        var scope = read(data, "scope", Scope.class);
        long generation = data.get("generation").getAsLong();
        var input = read(data, "input", Input.class);
        if ("beforeInvoke".equals(op)) {
            return stages.beforeInvoke(context(data, scope, generation, live, input));
        }
        var payload = new InvokeEnd(input, read(data, "receipt", Receipt.class));
        return stages.afterInvoke(context(data, scope, generation, () -> true, payload));
    }

    private CompletionStage<?> modelHook(String op, JsonObject data, BooleanSupplier live) {
        var round = round(data);
        return switch (op) {
            case "modelException" -> stages.onModelException(context(data, round.view(), () -> true,
                    new ModelFaultInfo(round, data.get("attempt").getAsInt(), text(data, "reason"))));
            case "beforeModel" -> stages.beforeModelCall(context(data, round.view(), live, round));
            case "afterModel" -> stages.afterModelCall(context(data, round.view(), live,
                    new ModelEnd(round, read(data, "answer", Answer.class), text(data, "prefix"))));
            case "afterRound" -> {
                var end = data.getAsJsonObject("completion");
                var payload = new RoundEnd(round, read(data, "answer", Answer.class), text(end, "kind"),
                        text(end, "prefix"), text(end, "winner"), text(end, "commit"), end.get("revision").getAsLong());
                yield stages.afterRound(context(data, round.view(), live, payload));
            }
            default -> throw new IllegalArgumentException(op);
        };
    }

    private CompletionStage<?> tool(long ticket, String op, JsonObject data, BooleanSupplier live) {
        String name = text(data, "name");
        var tools = Objects.requireNonNull(ports.executors().get(name));
        var stage = toolStages.get(name);
        return switch (op) {
            case "catalog" -> tools.refresh(text(data, "tenant"), text(data, "source"));
            case "accepted" -> {
                tools.completionObserver().ifPresent(observer -> observer.accepted(text(data, "group"), text(data, "call"),
                        data.get("attempt").getAsInt(), data.get("version").getAsLong()));
                yield completedStage(null);
            }
            case "revoke" -> {
                if (stage != null) stage.revoke(read(data, "revocation", ToolRevocation.class));
                yield completedStage(null);
            }
            case "releaseGroup" -> {
                if (stage != null) stage.releaseGroup(text(data, "group"));
                yield completedStage(null);
            }
            case "execute" -> JniSession.track(ticket, tools.execute(read(data, "execution", Execution.class),
                    new Reports(ticket)));
            default -> toolHook(op, data, live, tools, stage);
        };
    }

    private static CompletionStage<?> toolHook(String op, JsonObject data, BooleanSupplier live,
                                                Tools tools, StageTools stage) {
        var execution = read(data, "execution", Execution.class);
        return switch (op) {
            case "beforeTool" -> {
                var local = new AtomicReference<Report>();
                Consumer<Report> record = result -> {
                    if (!local.compareAndSet(null, Objects.requireNonNull(result)))
                        throw new IllegalArgumentException("duplicate local");
                };
                var before = stage == null ? tools.beforeToolCall(execution, live, record)
                        : stage.beforeToolCall(context(data, execution.scope(), execution.generation(), live,
                                new ToolStart(execution, record)));
                yield before.thenApply(call -> local.get() == null ? Map.of("call", call) : Map.of("local", local.get()));
            }
            case "toolException" -> {
                var evidence = read(data, "evidence", SendEvidence.class);
                String reason = text(data, "reason");
                yield stage == null ? tools.onToolException(execution, evidence, reason)
                        : stage.onToolException(context(data, execution.scope(), execution.generation(), () -> true,
                                new ToolFaultInfo(execution, evidence, reason)));
            }
            case "afterTool" -> project(data, live, tools, stage, execution);
            case "confirm" -> {
                confirm(data, tools, stage, execution);
                yield completedStage(null);
            }
            default -> throw new IllegalArgumentException(op);
        };
    }

    private static CompletionStage<?> project(JsonObject data, BooleanSupplier live, Tools tools,
                                               StageTools stage, Execution execution) {
        var fact = read(data, "fact", Report.class);
        var effects = new LinkedHashMap<String,String>();
        Consumer<Map<String,String>> append = items -> {
            check(live);
            items.forEach((key, value) -> {
                if (key == null || key.isBlank() || value == null || effects.putIfAbsent(key, value) != null)
                    throw new IllegalArgumentException("invalid projection action");
            });
        };
        var after = stage == null ? tools.afterToolCall(execution, fact, live, append)
                : stage.afterToolCall(context(data, execution.scope(), execution.generation(), live,
                        new ToolEnd(execution, fact, data.get("projectionId").getAsLong(), append)));
        return after.thenApply(report -> {
            var ordered = new ArrayList<List<String>>();
            effects.forEach((key, value) -> ordered.add(List.of(key, value)));
            return Map.of("report", report, "effects", ordered);
        });
    }

    private static void confirm(JsonObject data, Tools tools, StageTools stage, Execution execution) {
        long grant = data.get("grant").getAsLong();
        BooleanSupplier live = () -> JniSession.live(grant);
        check(live);
        var effects = new LinkedHashMap<String,String>();
        data.getAsJsonArray("effects").forEach(item -> {
            var pair = item.getAsJsonArray();
            effects.put(pair.get(0).getAsString(), pair.get(1).getAsString());
        });
        String delivery = text(data, "delivery");
        long version = data.get("version").getAsLong();
        if (stage == null) {
            tools.confirm(execution, delivery, version, effects);
        } else {
            var payload = new ToolConfirm(execution, delivery, version, data.get("projectionId").getAsLong(), effects);
            stage.confirm(context(data, execution.scope(), execution.generation(), live, payload));
        }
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
