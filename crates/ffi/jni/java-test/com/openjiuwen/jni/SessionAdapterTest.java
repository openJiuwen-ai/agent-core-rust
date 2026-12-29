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
}
