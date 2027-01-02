package com.openjiuwen.core.duplexagent;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.ObservedSession;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.Receipt;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.Session;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import java.util.function.Function;

import static org.junit.jupiter.api.Assertions.*;

class DuplexLocalInputTest {
    private static final ObjectMapper JSON = new ObjectMapper();

    private static DuplexReActAgent agent(HttpServer server, String id) {
        var config = new ReActAgentConfig();
        config.configureModelClient("OpenAI", "test",
                "http://127.0.0.1:" + server.getAddress().getPort(), "local", false);
        var card = AgentCard.builder().id(id).name(id).description("本地车控").build();
        var runtime = ReactRuntimeConfig.builder().agentId(id).reactConfig(config)
                .systemPrompt("车控助手").llmStreaming(true).build();
        var agent = new DuplexReActAgent(card, runtime);
        agent.configure(Map.of("enableSessionUaAtomicity", true));
        return agent;
    }

    // 用分片输出验证每次输入只交付一次封口正文。
    private static HttpServer model(List<JsonNode> requests) throws IOException {
        var server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/chat/completions", exchange -> {
            try (exchange) {
                requests.add(JSON.readTree(exchange.getRequestBody()));
                int n = requests.size();
                String reply = chunk(Map.of("role", "assistant", "content", "已完成"), "")
                        + chunk(Map.of("content", "操作" + n), "stop");
                byte[] body = (reply + "data: [DONE]\n\n").getBytes(StandardCharsets.UTF_8);
                exchange.getResponseHeaders().set("Content-Type", "text/event-stream");
                exchange.sendResponseHeaders(200, body.length);
                exchange.getResponseBody().write(body);
            }
        });
        server.start();
        return server;
    }

    private static String chunk(Map<String, Object> delta, String finish) throws IOException {
        var choice = JSON.createObjectNode().put("index", 0);
        choice.set("delta", JSON.valueToTree(delta));
        choice.put("finish_reason", finish.isEmpty() ? null : finish);
        return "data: " + JSON.writeValueAsString(Map.of("id", "chunk", "created", 1, "model", "local",
                "object", "chat.completion.chunk", "choices", List.of(choice))) + "\n\n";
    }

    @Test
    void runnerUsesTheSameConversationAcrossLocalCalls() throws Exception {
        var requests = new CopyOnWriteArrayList<JsonNode>();
        var server = model(requests);
        try (var agent = agent(server, "local_runner")) {
            for (int n = 1; n <= 2; n++) {
                var result = Runner.runAgent(agent, Map.of("query", "问题" + n,
                        "conversation_id", "local"), "session", null);
                assertEquals("已完成操作" + n, JSON.valueToTree(result).path("output").asText(), result::toString);
            }
            assertEquals(2, requests.size());
            assertTrue(requests.get(1).path("stream").asBoolean());
            assertEquals(List.of("车控助手", "问题1", "已完成操作1", "问题2"),
                    requests.get(1).path("messages").findValuesAsText("content"));
            assertSame(agent.getAbilityManager(), agent.getController().getAbilityManager());
            assertSame(agent.getConfig(), agent.getController().getConfig());
            assertNull(agent.getController().getTaskScheduler());
            agent.releaseSession("session");
            agent.releaseSession("session");
            var result = Runner.runAgent(agent, Map.of("query", "重新开始", "conversation_id", "local"), "session", null);
            assertEquals("已完成操作3", JSON.valueToTree(result).path("output").asText());
            assertEquals(List.of("车控助手", "重新开始"),
                    requests.get(2).path("messages").findValuesAsText("content"));
        } finally {
            server.stop(0);
        }
    }

    @Test
    void onlyBoundInputsCanPublishAndCallbackExceptionsDoNotPoisonThreads() throws Exception {
        var requests = new CopyOnWriteArrayList<JsonNode>();
        var server = model(requests);
        try (var agent = agent(server, "input_boundary").forSessions(60, 15);
             var other = agent(server, "input_boundary").forSessions()) {
            var session = agent.openSession(agent.scope("s"), Map.of()).toCompletableFuture().get(6, TimeUnit.SECONDS);
            assertSame(session, agent.openSession(agent.scope("s"), Map.of()).toCompletableFuture().get());
            assertThrows(IllegalArgumentException.class, () ->
                    agent.bind(session, "empty", Map.of(), null, null, ignored -> null));
            assertThrows(IllegalArgumentException.class, () ->
                    other.bind(session, "foreign", Map.of("query", "wrong"), null, null, ignored -> null));
            var sealed = new CopyOnWriteArrayList<String>();
            try (var dropped = agent.bind(session, "drop", Map.of("query", "drop"), null, null, ignored -> null)) {
                dropped.close();
                assertThrows(IllegalArgumentException.class, () -> session.submit(dropped.input()));
            }
            submitText(agent, session, "throw", text -> {
                throw new IllegalStateException("test callback");
            });
            var terminal = submitText(agent, session, "admit", sealed::add);
            assertEquals("COMMITTED", terminal.status());
            assertEquals(List.of("已完成操作2"), sealed);
            assertEquals(2, requests.size());
            assertFalse(requests.get(1).toString().contains("drop"));
        } finally {
            server.stop(0);
        }
    }

    private static Receipt submitText(DuplexReActAgent agent, Session session, String query,
                                      Consumer<String> onSeal) throws Exception {
        try (var endpoint = agent.bind(session, query, Map.of("query", query), null, null, sealObserver(onSeal))) {
            var request = session.submit(endpoint.input());
            assertEquals("ADMITTED", request.admitted().toCompletableFuture().get(6, TimeUnit.SECONDS).status());
            return request.completed().toCompletableFuture().get(6, TimeUnit.SECONDS);
        }
    }

    private static Function<String, String> sealObserver(Consumer<String> onSeal) {
        return raw -> {
            var event = parse(raw);
            if ("seal".equals(event.path("event").asText())) {
                onSeal.accept(event.path("text").asText());
            }
            return null;
        };
    }

    @Test
    void onlyExplicitRealtimeAudioOptsIntoInterruptionAndRejoin() throws Exception {
        var server = model(new CopyOnWriteArrayList<>());
        try (var agent = agent(server, "live_voice").forSessions()) {
            var session = agent.openSession(agent.scope("voice"), Map.of()).toCompletableFuture().get(5, TimeUnit.SECONDS);
            for (String name : List.of("", "  ", "vehicle")) {
                var config = JSON.writeValueAsString(Map.of(
                        "fcEndpoint", "http://127.0.0.1:" + server.getAddress().getPort() + "/audio",
                        "fcModel", "audio", "fcSystemPrompt", "助手", "interruptibleTool", name));
                try (var bound = agent.bind(session, "turn-" + name, Map.of("query", "调温"),
                        new byte[7680], config, ignored -> null)) {
                    var attributes = bound.input().attributes();
                    assertEquals(Boolean.toString(!name.isBlank()), attributes.get("duplex.preemptActiveRound"));
                    assertEquals(name.isBlank() ? null : name, attributes.get("duplex.rejoinTool"));
                }
            }
        } finally {
            server.stop(0);
        }
    }

    @Test
    void voiceDecisionIsSilentOnRejectionAndReusedAfterAcceptance() throws Exception {
        var requests = new CopyOnWriteArrayList<JsonNode>();
        var sealed = new CopyOnWriteArrayList<String>();
        var server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/audio", exchange -> {
            try (exchange) {
                requests.add(JSON.readTree(exchange.getRequestBody()));
                String text = requests.size() == 1 ? "<tool_call>reject()</tool_call>" : "语音确认";
                var message = Map.of("role", "assistant", "content", text);
                var body = JSON.writeValueAsBytes(Map.of("choices", List.of(Map.of("message", message))));
                exchange.getResponseHeaders().set("Content-Type", "application/json");
                exchange.sendResponseHeaders(200, body.length);
                exchange.getResponseBody().write(body);
            }
        });
        server.start();
        try (var agent = agent(server, "local_voice").forSessions()) {
            var session = (ObservedSession) agent.openSession(agent.scope("voice"), Map.of())
                    .toCompletableFuture().get(5, TimeUnit.SECONDS);
            var options = JSON.writeValueAsString(Map.of(
                    "fcEndpoint", "http://127.0.0.1:" + server.getAddress().getPort() + "/audio",
                    "fcModel", "audio", "fcSystemPrompt", "助手"));
            var observer = sealObserver(sealed::add);
            String noise = "拒识样本";
            try (var rejected = agent.bind(session, noise, Map.of("query", noise),
                    new byte[7680], options, observer)) {
                var input = rejected.input();
                var answer = session.evaluate(input).toCompletableFuture().get(5, TimeUnit.SECONDS);
                assertTrue(sealed.isEmpty());
                assertTrue(answer.silent());
                assertFalse(rejected.accept(answer));
                assertThrows(IllegalArgumentException.class, () -> session.submit(input));
            }
            String command = "新指令";
            try (var accepted = agent.bind(session, command, Map.of("query", command),
                    new byte[7680], options, observer)) {
                var input = accepted.input();
                var answer = session.evaluate(input).toCompletableFuture().get(5, TimeUnit.SECONDS);
                assertTrue(sealed.isEmpty());
                assertFalse(answer.silent());
                assertTrue(accepted.accept(answer));
                var receipt = session.submit(input).completed().toCompletableFuture().get(5, TimeUnit.SECONDS);
                assertEquals("COMMITTED", receipt.status());
            }
            assertEquals(List.of("语音确认"), sealed);
            assertEquals(2, requests.size());
            assertFalse(requests.get(1).toString().contains(noise));
        } finally {
            server.stop(0);
        }
    }

    @Test
    void provisionalInputIsNotSubmittedOrReroutedAfterRelease() throws Exception {
        var requests = new CopyOnWriteArrayList<JsonNode>();
        var server = model(requests);
        try (var agent = agent(server, "cancel_input")) {
            var scope = agent.scope("s");
            var first = agent.openSession(scope, Map.of()).toCompletableFuture().get(5, TimeUnit.SECONDS);
            try (var pending = agent.bind(first, "pending", Map.of("query", "pending"), null, null, raw -> null)) {
                first.release("reopen").toCompletableFuture().get(5, TimeUnit.SECONDS);
                var next = agent.openSession(scope, Map.of()).toCompletableFuture().get(5, TimeUnit.SECONDS);
                assertNotSame(first, next);
                assertThrows(IllegalArgumentException.class, () -> next.submit(pending.input()));
                assertEquals("REJECTED", first.submit(pending.input()).completed().toCompletableFuture().get().status());
            }
            var response = Runner.runAgent(agent, Map.of("query", "next", "conversation_id", "s"), "s", null);
            assertEquals("已完成操作1", JSON.valueToTree(response).path("output").asText());
            assertEquals(1, requests.size());
            assertEquals(List.of("车控助手", "next"), requests.get(0).path("messages").findValuesAsText("content"));
        } finally {
            server.stop(0);
        }
    }

    private static JsonNode parse(String json) {
        try {
            return JSON.readTree(json);
        } catch (IOException e) {
            throw new IllegalArgumentException(e);
        }
    }
}
