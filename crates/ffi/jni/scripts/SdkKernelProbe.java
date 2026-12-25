import com.openjiuwen.core.awareness.expression.ExpressionEngine;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.core.duplexagent.sessionadapter.A2aCallAdapter;
import com.openjiuwen.core.duplexagent.sessionadapter.McpCallAdapter;
import com.openjiuwen.core.duplexagent.sessionadapter.RpcTransport;
import com.openjiuwen.core.duplexagent.sessionloop.SessionEngine;
import java.net.URI;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionStage;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.TimeUnit;

import static java.util.concurrent.CompletableFuture.completedStage;

/** 在 Spring Boot 实际类加载器内运行，不启动服务或访问网络。 */
public final class SdkKernelProbe implements Hooks, Output {
    private SdkKernelProbe() {}

    public static void main(String[] args) throws Exception {
        Class.forName("com.yinwang.agentcommonsdk.jiuwen.sessionadapter.SessionRegistration");
        var source = SessionEngine.class.getProtectionDomain().getCodeSource().getLocation().toString();
        if (!source.contains("agent-core-rust-")) throw new AssertionError("Unexpected SessionEngine " + source);
        if (!ExpressionEngine.evaluate("${speed} < 20 && true", Map.of("speed", 12)))
            throw new AssertionError("expression");
        if (!A2aCallAdapter.rpc("http://localhost").getPath().equals("/a2a/jsonrpc"))
            throw new AssertionError("protocol");
        Class.forName("com.openjiuwen.core.duplexagent.sessionloop.AgentRuntime");
        Class.forName("com.openjiuwen.core.duplexagent.sessionloop.SessionMailbox");
        new SdkKernelProbe().checkSession();
        if (Boolean.getBoolean("openjiuwen.catalog.poll")) checkPolling();
        System.out.println("JNI probe OK");
    }

    private static <T> T await(CompletionStage<T> stage) throws Exception {
        return stage.toCompletableFuture().get(8, TimeUnit.SECONDS);
    }

    private static Receipt applied(String id, long version) {
        return new Receipt(id, "APPLIED", "", version, Optional.empty());
    }

    private final List<String> sent = new CopyOnWriteArrayList<>();

    private void checkSession() throws Exception {
        var scope = new Scope("tenant", "probe", "device", "offline-session");
        var definition = new Definition(scope.agentId(), "SA", "{}", List.of(), List.of());
        var ports = new Bindings(this, (id, generation) -> SessionEngine.context(
                minimum -> completedStage(new Snapshot(minimum, List.of(), Map.of(), Map.of(), false)),
                (input, use) -> completedStage(input.input()), (write, view) -> write,
                write -> {
                    var results = new HashMap<String, Receipt>();
                    write.parts().keySet().forEach(key -> results.put(key, applied(key, write.revision())));
                    return completedStage(results);
                }, key -> completedStage(Map.of())), this, (input, sink) -> {
            var answer = new Answer("reply", List.of(), false, Map.of());
            sink.accept(new Frame(1, "reply", false, Optional.of(answer)));
            return new Handle() {
                @Override public void cancel(String reason) {}
                @Override public CompletionStage<Receipt> stopped() {
                    return completedStage(applied("model", 0));
                }
            };
        }, Map.of(), Map.of(), Optional.empty());
        var agent = SessionEngine.start(definition, ports);
        try {
            var session = await(agent.openSession(scope, Map.of()));
            var input = new Input("input", "hello", Optional.empty(), Duration.ofSeconds(5), Map.of());
            var result = await(session.submit(input).completed());
            if (!"COMMITTED".equals(result.status())) throw new AssertionError(result);
            await(session.release("done"));
            if (!"reply".equals(String.join("", sent))) throw new AssertionError(sent);
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Override public CompletionStage<View> beforeRound(View view) { return completedStage(view); }
    @Override public CompletionStage<RoundInput> beforeModelCall(RoundInput input) { return completedStage(input); }
    @Override public CompletionStage<Answer> afterModelCall(RoundInput input, Answer answer) {
        return completedStage(answer);
    }
    @Override public CompletionStage<Answer> afterRound(RoundInput input, Answer answer, String completion) {
        return completedStage(answer);
    }
    @Override public CompletionStage<Answer> failure(View view, List<Message> input, String reason) {
        return CompletableFuture.failedStage(new IllegalStateException(reason));
    }
    @Override public CompletionStage<Receipt> send(View view, long seq, String text) {
        sent.add(text);
        return completedStage(applied(view.originId(), view.revision()));
    }
    @Override public CompletionStage<Receipt> end(View view, String reason) {
        return completedStage(applied(view.originId(), view.revision()));
    }

    private static void checkPolling() throws Exception {
        RpcTransport wire = (req, result, sent) -> {
            sent.run();
            switch (req.method()) {
                case "tools/call" -> result.accept("{\"task\":{\"taskId\":\"probe\",\"status\":\"pending\"}}");
                case "tasks/get" -> result.accept("{\"taskId\":\"probe\",\"status\":\"completed\"}");
                case "tasks/result" -> result.accept("{\"content\":[{\"text\":\"ok\"}]}");
                default -> result.accept("{}");
            }
            return Optional.empty();
        };
        var scope = new Scope("tenant", "media", "device", "probe");
        var execution = new Execution(scope, "group", new Call("call", "ui_agent", "{}"), 1,
                "op", 1, Duration.ofSeconds(5), Optional.empty(), false, "U", 1, "LONG");
        var mcp = new McpCallAdapter(Map.of(), request -> new McpCallAdapter.Route(
                URI.create("http://localhost/mcp"), Map.of(), "{}", "ui_agent", true, "working"), wire, Runnable::run);
        List<ReportKind> reports = new CopyOnWriteArrayList<>();
        var handle = mcp.execute(execution, report -> {
            reports.add(report.kind());
            return new Receipt(report.deliveryId(), "ACCEPTED", "", 0, Optional.empty());
        });
        handle.stopped().toCompletableFuture().get(8, TimeUnit.SECONDS);
        if (!reports.contains(ReportKind.COMPLETED)) throw new AssertionError(reports);
    }
}
