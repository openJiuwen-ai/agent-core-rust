package com.openjiuwen.jni;

import com.google.gson.JsonParser;
import com.openjiuwen.core.awareness.expression.ExpressionEngine;
import com.openjiuwen.core.awareness.expression.ExpressionError;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.core.duplexagent.sessionadapter.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

import java.net.URI;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;

import static org.junit.jupiter.api.Assertions.*;

@Timeout(15)
class SessionAdapterTest {
    @Test void releasingScopeBeforeStreamDispatchCannotMoveOldRevisionsToNewClient() throws Exception {
        var queue = new LinkedBlockingQueue<Runnable>();
        var revisions = new CopyOnWriteArrayList<Long>();
        RpcTransport peer = (req, data, sent) -> {
            var metadata = JsonParser.parseString(req.paramsJson()).getAsJsonObject()
                    .getAsJsonObject("message").getAsJsonObject("metadata");
            revisions.add(metadata.get("minRevision").getAsLong());
            sent.run();
            data.accept("""
                    {"id":"task","status":{"state":"COMPLETED","message":{
                        "parts":[{"text":"done"}],"metadata":{"revision":7}}}}
                    """);
            return Optional.empty();
        };
        var scope = new Scope("tenant", "host", "device", "s");
        var remote = new RemoteAgent(peer, queue::add, ignored -> {});
        var message = new RemoteMessage("car", URI.create("http://localhost"), "查询");
        var budget = Duration.ofSeconds(5);
        assertEquals("done", remote.invoke(new RemoteCall(scope, "car", "a", budget), message).text());
        var result = new CompletableFuture<RemoteResult>();
        var stream = remote.stream(new RemoteCall(scope, "car", "b", budget), message, result::complete);
        remote.release(scope);
        queue.remove().run();
        stream.stopped().toCompletableFuture().get(5, TimeUnit.SECONDS);
        assertEquals("done", result.get(5, TimeUnit.SECONDS).text());
        assertEquals("done", remote.invoke(new RemoteCall(scope, "car", "c", budget), message).text());
        assertEquals(List.of(0L, 7L, 0L), revisions);
        remote.release(scope);
    }

    @Test void discoversRelativeA2aServicesWithoutRelaxingInstanceValidation() {
        assertEquals(URI.create("/a2a/jsonrpc"), A2aCallAdapter.rpc(""));
        assertEquals(URI.create("navi/a2a/jsonrpc"), A2aCallAdapter.rpc("navi///"));
        assertEquals(URI.create("/custom/jsonrpc"), A2aCallAdapter.rpc("/custom/jsonrpc/"));
        assertEquals(List.of(URI.create("http://localhost:8080/a2a/jsonrpc")),
                A2aCallAdapter.instances(List.of("http://localhost:8080"), "navi"));
        assertThrows(IllegalArgumentException.class,
                () -> A2aCallAdapter.instances(List.of("navi"), ""));
        assertThrows(IllegalArgumentException.class,
                () -> A2aCallAdapter.instances(List.of("http://localhost"), "https://localhost"));
    }

    @Test void resolvesSdkVariablesWithoutCreatingAWorkflowSession() {
        String expression = "${主驾车门} == '开' && ${车速} < 20";
        assertTrue(ExpressionEngine.evaluate(expression, Map.of("主驾车门", "开", "车速", 15)));
        assertFalse(ExpressionEngine.evaluate(expression, Map.of("主驾车门", "开", "车速", 15, "${车速}", 40)));
        assertTrue(ExpressionEngine.evaluate("is_empty(${missing}) && is_not_empty(${items})",
                Map.of("items", List.of(1, 2))));
        assertTrue(ExpressionEngine.evaluate("true && 1 + 2 < 4"));
        assertTrue(ExpressionEngine.evaluate(null));
        assertThrows(ExpressionError.class, () -> ExpressionEngine.evaluate("not_a_var == 1"));
        assertThrows(ExpressionError.class, () -> ExpressionEngine.evaluate("1 + "));
    }

    @Test void preservesExplicitNullAndIntegerPrecisionWhenApplyingToolDefaults() {
        var schema = Map.<String,Object>of("type", "object", "required", List.of("id"),
                "properties", Map.of("id", Map.of("type", "integer"), "count", Map.of("default", 3)));
        var payload = new McpPayload();
        assertTrue(payload.prepare(schema, "{}").isEmpty());
        var original = "{\"id\":9007199254740993,\"count\":null}";
        assertEquals(original, payload.prepare(schema, original).orElseThrow());
        assertEquals("{\"id\":1,\"count\":3}", payload.prepare(schema, "{\"id\":1}").orElseThrow());
        assertEquals("hello", McpResult.parse("{\"content\":[{\"text\":\"hello\"}]}").singleText().orElseThrow());
    }

    @Test void discoveryKeepsFilterOrderAndRejectsStaleVersions() throws Exception {
        var requested = new CopyOnWriteArrayList<String>();
        RpcTransport peer = (req, data, sent) -> {
            sent.run();
            switch (req.method()) {
                case "tools/version" -> {
                    requested.add(req.address().getRawQuery());
                    data.accept("{\"tools_version\":\"v" + requested.size() + "\"}");
                }
                case "initialize" -> data.accept("{\"protocolVersion\":\"2025-11-25\"}");
                case "tools/list" -> data.accept("{\"tools\":[{\"name\":\"nav\"}]}");
                case "notifications/initialized" -> {}
                default -> throw new IllegalArgumentException(req.method());
            }
            return Optional.empty();
        };
        var filters = new LinkedHashMap<String,String>();
        filters.put("tenantId", "a&b");
        filters.put("deviceModel", "model 1");
        var adapter = new McpCallAdapter(Map.of(), ignored -> fail("unexpected execution"), peer, Runnable::run);
        var catalog = new McpCatalog(adapter, URI.create("http://localhost/tools"), Map.of(), filters, "{}");
        var version = catalog.probe();
        assertEquals("v1", version);
        assertThrows(IllegalStateException.class, () -> catalog.list(version));
        assertEquals(Collections.nCopies(2, "tenantId=a%26b&deviceModel=model+1"), requested);
    }

    @Test void terminalDelegationIsVisibleOnlyOnItsOriginalConnection() throws Exception {
        var rpc = new A2aRpcHandler(new A2aIngressAdapter());
        var headers = Map.of("x-jiuwen-a2a-affinity-key", "link");
        var request = rpc.parse("""
                {"id":1,"method":"SendStreamingMessage","params":{"message":{
                  "contextId":"ctx","messageId":"msg","parts":[{"text":"导航"}],
                  "metadata":{"remainingMs":8000,"minRevision":5}}}}
                """, headers);
        assertEquals("导航", request.send().query());
        assertEquals(5, request.send().minimum());
        assertTrue(request.send().deadline() > System.nanoTime());
        var events = new ArrayList<String>();
        var publisher = request.publisher(events::add);
        publisher.announce("task");
        publisher.accept(new Reply("task", "reply", "FINAL", "", "{}"), "完成", "{}");
        assertTrue(publisher.terminal().orElseThrow().contains("TASK_STATE_COMPLETED"));
        var query = "{\"id\":2,\"method\":\"GetTask\",\"params\":{\"id\":\"task\"}}";
        assertTrue(rpc.parse(query, headers).control().toCompletableFuture().get().contains("完成"));
        assertTrue(rpc.parse(query, Map.of()).control().toCompletableFuture().get().contains("task not found"));
        rpc.clear();
        assertTrue(rpc.parse(query, headers).control().toCompletableFuture().get().contains("task not found"));
    }

    @Test void requestSchemaOverridesOnlyTheNamedTool() {
        var catalog = Map.<String,Object>of("properties", Map.of("speed", Map.of("default", 2)));
        var metadata = Map.of(McpPayload.INPUT_SCHEMA_META_KEY, Map.of("fan", Map.of("required", List.of("zone"))));
        var payload = new McpPayload();
        assertTrue(payload.prepare("fan", metadata, catalog, "{}").isEmpty());
        assertEquals("{\"speed\":2}", payload.prepare("other", metadata, catalog, "{}").orElseThrow());
        assertTrue(McpPayload.requestSchema(Map.of("_input_schema", Map.of("fan", Map.of())), "fan").isEmpty());
    }

    @Test void workingStatusUsesClientTokensAndPreservesTheOriginalMessage() throws Exception {
        var messages = new McpTaskStatusMessagePolicy("WAIT", "RUN", "RESUME", s -> s.substring(2));
        assertTrue(messages.isQueued("x: wait "));
        assertFalse(McpTaskStatusMessagePolicy.defaults().isQueued("x: wait "));
        var methods = new CopyOnWriteArrayList<String>();
        RpcTransport wire = (req, result, sent) -> {
            sent.run();
            methods.add(req.method());
            result.accept(switch (req.method()) {
                case "tools/call" -> "{\"taskId\":\"t\",\"status\":\"working\",\"statusMessage\":\"x: wait \"}";
                case "tasks/get" -> "{\"taskId\":\"t\",\"status\":\"completed\"}";
                case "tasks/result" -> "{\"ok\":true}";
                default -> throw new IllegalArgumentException(req.method());
            });
            return Optional.empty();
        };
        var adapter = new McpCallAdapter(Map.of(), e -> new McpCallAdapter.Route(
                URI.create("http://localhost"), Map.of(), "{}", "fan", true, "working", Optional.empty(),
                "2025-11-25"), wire, Runnable::run, messages, route -> new McpCallAdapter.ControlAuth(
                () -> fail("unused control must not fetch credentials"), () -> false));
        var call = new Execution(new Scope("tenant", "agent", "device", "s"), "g", new Call("c", "fan", "{}"),
                1, "op", 1, Duration.ofSeconds(5), Optional.empty(), false, "U", 1, "SHORT");
        var reports = new CopyOnWriteArrayList<Report>();
        adapter.execute(call, report -> {
            reports.add(report);
            return new Receipt(report.deliveryId(), "APPLIED", "", report.version(), Optional.empty());
        }).stopped().toCompletableFuture().get(5, TimeUnit.SECONDS);
        assertEquals(List.of("tools/call", "tasks/get", "tasks/result"), methods);
        assertEquals(List.of(ReportKind.STARTED, ReportKind.CONTROL, ReportKind.COMPLETED),
                reports.stream().map(Report::kind).toList());
        assertEquals("x: wait ", JsonParser.parseString(reports.get(1).payloadJson())
                .getAsJsonObject().get("statusMessage").getAsString());
    }

    @Test void cancellingBeforeDispatchDoesNotSendOrRetry() throws Exception {
        var queue = new LinkedBlockingQueue<Runnable>();
        var requests = new CopyOnWriteArrayList<String>();
        var results = new CopyOnWriteArrayList<RemoteResult>();
        RpcTransport peer = (req, data, sent) -> {
            requests.add(req.method());
            throw new IllegalStateException("unexpected request");
        };
        var remote = new RemoteAgent(peer, queue::add, ignored -> {});
        var scope = new Scope("tenant", "host", "device", "queued");
        var message = new RemoteMessage("car", URI.create("http://localhost"), "查询");
        var stream = remote.stream(new RemoteCall(scope, "car", "queued", Duration.ofSeconds(5)),
                message, results::add);
        stream.cancel("explicit");
        queue.remove().run();
        stream.stopped().toCompletableFuture().get(5, TimeUnit.SECONDS);
        assertTrue(requests.isEmpty());
        assertEquals(1, results.size());
        var fact = results.get(0).report();
        assertEquals(ReportKind.CANCELLED, fact.kind());
        assertEquals(SendEvidence.NOT_SENT, fact.evidence());
        assertFalse(fact.retryable());
        remote.release(scope);
    }

    @Test void controlAuthRefreshesOnlyTheCancellationWithoutResendingBusiness() throws Exception {
        var working = new CompletableFuture<Void>();
        var cancelled = new CompletableFuture<Void>();
        var credentials = new CopyOnWriteArrayList<String>();
        var methods = new CopyOnWriteArrayList<String>();
        var renewed = new java.util.concurrent.atomic.AtomicBoolean();
        RpcTransport peer = (request, result, sent) -> {
            sent.run();
            methods.add(request.method());
            switch (request.method()) {
                case "tools/call" -> result.accept("{\"taskId\":\"t\",\"status\":\"working\"}");
                case "tasks/get" -> {
                    working.complete(null);
                    cancelled.get(4, TimeUnit.SECONDS);
                    result.accept("{\"taskId\":\"t\",\"status\":\"cancelled\"}");
                }
                case "tasks/cancel" -> {
                    credentials.add(request.headers().get("Authorization"));
                    if (credentials.size() == 1) RpcTransport.checkStatus(401);
                    result.accept("{\"taskId\":\"t\",\"status\":\"cancelled\"}");
                    cancelled.complete(null);
                }
                default -> throw new IllegalStateException(request.method());
            }
            return Optional.empty();
        };
        var auth = new McpCallAdapter.ControlAuth(
                () -> Map.of("Authorization", renewed.get() ? "fresh" : "initial"),
                () -> renewed.compareAndSet(false, true));
        var client = new McpCallAdapter(Map.of(), request -> new McpCallAdapter.Route(
                URI.create("http://localhost"), Map.of(), "{}", "fan", true, "progress",
                Optional.empty(), "2025-11-25"), peer, Runnable::run,
                McpTaskStatusMessagePolicy.defaults(), route -> auth);
        var call = new Execution(new Scope("tenant", "agent", "device", "s"), "g", new Call("c", "fan", "{}"),
                1, "op", 1, Duration.ofSeconds(8), Optional.empty(), false, "U", 1, "LONG");
        var handle = client.execute(call, report ->
                new Receipt(report.deliveryId(), "APPLIED", "", report.version(), Optional.empty()));
        working.get(3, TimeUnit.SECONDS);
        handle.cancel("stop");
        var stop = handle.stopped().toCompletableFuture().get(6, TimeUnit.SECONDS);
        assertEquals(List.of("tools/call", "tasks/get", "tasks/cancel", "tasks/cancel"), methods);
        assertEquals(List.of("initial", "fresh"), credentials);
        assertEquals("CANCEL_APPLIED", stop.reason());
    }

    @Test void readBackRequiresWireIoAndNeverRetriesDelivery() throws Exception {
        for (var receiverFails : List.of(true, false)) {
            var methods = new CopyOnWriteArrayList<String>();
            var results = new CopyOnWriteArrayList<RemoteResult>();
            var error = new CompletionException(new java.io.IOException("private"));
            RpcTransport wire = (request, data, sent) -> {
                methods.add(request.method());
                sent.run();
                String state = "GetTask".equals(request.method()) ? "COMPLETED" : "WORKING";
                data.accept("{\"id\":\"t\",\"status\":{\"state\":\"" + state
                        + "\",\"message\":{\"parts\":[{\"text\":\"event\"}]}}}");
                if (!receiverFails && "WORKING".equals(state)) throw error;
                return Optional.empty();
            };
            var client = new RemoteAgent(wire, Runnable::run, ignored -> {});
            var call = new RemoteCall(new Scope("t","a","d","s"), "car", "k", Duration.ofSeconds(5));
            var route = new RemoteMessage("car", URI.create("http://localhost"), "query");
            client.stream(call, route, result -> {
                results.add(result);
                if (receiverFails && result.kind() == ReportKind.WORKING) throw error;
            }).stopped().toCompletableFuture().get(5, TimeUnit.SECONDS);
            assertEquals(2, results.size());
            assertEquals(ReportKind.WORKING, results.get(0).kind());
            if (receiverFails) {
                assertEquals(List.of("SendStreamingMessage"), methods);
                assertEquals(ReportKind.ATTEMPT_FAILED, results.get(1).kind());
                assertEquals("{\"error\":\"DELIVERY_FAILED\"}", results.get(1).report().payloadJson());
                assertEquals(SendEvidence.SENT, results.get(1).report().evidence());
            } else {
                assertEquals(List.of("SendStreamingMessage", "GetTask"), methods);
                assertEquals(ReportKind.COMPLETED, results.get(1).kind());
            }
            client.release(call.scope());
        }
    }
}
