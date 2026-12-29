package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime;
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.DuplexVoiceRuntime;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;

import static org.junit.jupiter.api.Assertions.*;

class DuplexLocalRuntimeTest {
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

    // 两个端侧工程默认都以 SSE 请求模型，测试同时覆盖工具参数分片和文本分片。
    private static HttpServer model(int actions, List<JsonNode> requests) throws IOException {
        var server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/chat/completions", exchange -> {
            try (exchange) {
                requests.add(JSON.readTree(exchange.getRequestBody()));
                int n = requests.size();
                String reply;
                if (n <= actions) {
                    var call = Map.of("index", 0, "type", "function", "id", "control-" + n,
                            "function", Map.of("name", "controlFan", "arguments", "{\"speed\":"));
                    var tail = Map.of("index", 0, "function", Map.of("arguments", n + "}"));
                    reply = chunk(Map.of("role", "assistant", "tool_calls", List.of(call)), "")
                            + chunk(Map.of("tool_calls", List.of(tail)), "tool_calls");
                } else {
                    reply = chunk(Map.of("role", "assistant", "content", "已完成"), "")
                            + chunk(Map.of("content", "操作" + n), "stop");
                }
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
        var server = model(0, requests);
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
    void textAndAudioShareOnlyCommittedHistoryInBothDirections() throws Exception {
        var requests = new CopyOnWriteArrayList<JsonNode>();
        var voiceRequests = new LinkedBlockingQueue<JsonNode>();
        var server = model(0, requests);
        server.createContext("/voice", exchange -> {
            try (exchange) {
                voiceRequests.add(JSON.readTree(exchange.getRequestBody()));
                byte[] body = JSON.writeValueAsBytes(Map.of("choices", List.of(Map.of("message",
                        Map.of("role", "assistant", "content", "已收到语音")))));
                exchange.getResponseHeaders().set("Content-Type", "application/json");
                exchange.sendResponseHeaders(200, body.length);
                exchange.getResponseBody().write(body);
            }
        });
        var config = new DuplexVoiceRuntime.Config("http://127.0.0.1:" + server.getAddress().getPort()
                + "/voice", "", "audio", "车控助手");
        var audio = new LinkedBlockingQueue<String>();
        var events = new LinkedBlockingQueue<String>();
        try (var agent = agent(server, "local_mixed");
             var text = DuplexAgentTurnRuntime.attach(agent);
             var voice = DuplexVoiceRuntime.attach(agent, "same", config)) {
            text.setListener(events::offer);
            voice.setListener(audio::offer);
            text.startTurn("same", "{\"query\":\"文字消息\"}", "t1");
            take(events, "TURN_STARTED", "t1");
            take(events, "TURN_MERGED", "t1");
            take(events, "TURN_COMPLETED", "t1");
            voice.start();
            voice.pushAudio(new byte[7680]);
            voice.onAsrFinal("u1", "语音请求", "");
            var spoken = voiceRequests.poll(8, TimeUnit.SECONDS);
            assertNotNull(spoken, audio::toString);
            String messages = spoken.path("messages").toString();
            assertTrue(messages.contains("文字消息") && messages.contains("已完成操作1"));
            JsonNode event;
            do {
                String raw = audio.poll(8, TimeUnit.SECONDS);
                assertNotNull(raw);
                event = JSON.readTree(raw);
                assertNotEquals("ERROR", event.path("type").asText(), raw);
            } while (!event.path("type").asText().equals("REPLY"));
            voice.stop();
            text.startTurn("same", "{\"query\":\"继续\"}", "t2");
            take(events, "TURN_STARTED", "t2");
            take(events, "TURN_MERGED", "t2");
            take(events, "TURN_COMPLETED", "t2");
            assertEquals(List.of("车控助手", "文字消息", "已完成操作1", "语音请求", "已收到语音", "继续"),
                    requests.get(1).path("messages").findValuesAsText("content"));
        } finally {
            server.stop(0);
        }
    }

    @Test
    void cancellationAndModelFailureAreTerminalWithoutAnAnswer() throws Exception {
        var entered = new CountDownLatch(1);
        var release = new CountDownLatch(1);
        var timedOut = new AtomicBoolean();
        var server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/chat/completions", exchange -> {
            try (exchange) {
                JSON.readTree(exchange.getRequestBody());
                entered.countDown();
                if (!release.await(8, TimeUnit.SECONDS)) {
                    timedOut.set(true);
                    return;
                }
                exchange.sendResponseHeaders(400, -1);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        });
        server.start();
        var events = new LinkedBlockingQueue<String>();
        try (var agent = agent(server, "local_error");
             var runtime = DuplexAgentTurnRuntime.attach(agent)) {
            runtime.setListener(events::offer);
            runtime.startTurn("local", "{\"query\":\"等一下\"}", "cancel");
            take(events, "TURN_STARTED", "cancel");
            assertTrue(entered.await(6, TimeUnit.SECONDS));
            assertTrue(runtime.cancelTurn("cancel"));
            assertFalse(runtime.cancelTurn("cancel"));
            take(events, "TURN_CANCELLED", "cancel");
            release.countDown();
            runtime.startTurn("local", "{\"query\":\"再试\"}", "fail");
            take(events, "TURN_STARTED", "fail");
            var error = take(events, "TURN_FAILED", "fail");
            assertFalse(timedOut.get(), "模拟模型等待取消超时");
            assertFalse(error.at("/error/message").asText().isBlank());
            assertFalse(runtime.cancelTurn("fail"));
        } finally {
            release.countDown();
            server.stop(0);
        }
    }

    @Test
    void independentHostsCanReuseBothSessionAndTurnIds() throws Exception {
        var requests = new CopyOnWriteArrayList<JsonNode>();
        var server = model(0, requests);
        var a = new LinkedBlockingQueue<String>();
        var b = new LinkedBlockingQueue<String>();
        try (var first = agent(server, "host_a"); var second = agent(server, "host_b");
             var left = DuplexAgentTurnRuntime.attach(first); var right = DuplexAgentTurnRuntime.attach(second)) {
            left.setListener(a::offer);
            right.setListener(b::offer);
            left.startTurn("same", "{\"query\":\"左侧\"}", "same");
            right.startTurn("same", "{\"query\":\"右侧\"}", "same");
            for (var events : List.of(a, b)) {
                take(events, "TURN_STARTED", "same");
                take(events, "TURN_MERGED", "same");
                take(events, "TURN_COMPLETED", "same");
            }
            left.close();
            right.startTurn("same", "{\"query\":\"继续\"}", "same");
            take(b, "TURN_STARTED", "same");
            take(b, "TURN_MERGED", "same");
            take(b, "TURN_COMPLETED", "same");
            assertTrue(a.isEmpty() && b.isEmpty());
        } finally { server.stop(0); }
    }

    // 测试框架会主动结束测试进程，须用独立 JVM 检测阻止正常退出的原生线程。
    @Test
    void closingLocalTurnsAllowsJvmShutdown(@org.junit.jupiter.api.io.TempDir Path temp) throws Exception {
        var output = temp.resolve("local-turn.log");
        var builder = new ProcessBuilder(
                Path.of(System.getProperty("java.home"), "bin", "java").toString(),
                "-cp", System.getProperty("java.class.path"), ExitProbe.class.getName());
        builder.environment().put("RUST_LOG", "info");
        var child = builder.redirectErrorStream(true).redirectOutput(output.toFile()).start();
        try {
            if (!child.waitFor(30, TimeUnit.SECONDS)) {
                fail("关闭双工轮次后 JVM 未退出\n" + Files.readString(output));
            }
            assertEquals(0, child.exitValue(), Files.readString(output));
        } finally {
            if (child.isAlive()) {
                child.destroyForcibly().waitFor();
            }
        }
    }

    public static final class ExitProbe {
        public static void main(String[] args) throws Exception {
            checkHandoff(false);
        }
    }

    @Test
    void bothToolResultsAreAnnouncedByTheNewTurn() throws Exception {
        checkHandoff(false);
    }

    @Test
    void lateToolResultIsAnnouncedAfterTheForegroundFinishes() throws Exception {
        checkHandoff(true);
    }

    private static JsonNode take(BlockingQueue<String> events, String type, String turn) throws Exception {
        var raw = events.poll(10, TimeUnit.SECONDS);
        assertNotNull(raw, "等待 " + turn + " 的 " + type);
        var event = JSON.readTree(raw);
        assertEquals(type, event.path("type").asText(), raw);
        assertEquals(turn, event.path("turnId").asText(), raw);
        return event.path("payload");
    }

    private static Map<String, String> controlFan(Map<String, Object> input, List<JsonNode> args,
                                                  CountDownLatch entered, CountDownLatch release,
                                                  CountDownLatch second) {
        args.add(JSON.valueToTree(input));
        if (args.size() == 1) {
            entered.countDown();
            try {
                if (!release.await(15, TimeUnit.SECONDS)) {
                    return Map.of("error", "等候测试释放超时");
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return Map.of("error", "工具被中断");
            }
        } else {
            second.countDown();
        }
        return Map.of("output", "风速" + ((Number) input.get("speed")).intValue());
    }

    private static void checkHandoff(boolean late) throws Exception {
        var requests = new CopyOnWriteArrayList<JsonNode>();
        var server = model(2, requests);
        var entered = new CountDownLatch(1);
        var release = new CountDownLatch(1);
        var second = new CountDownLatch(1);
        var events = new LinkedBlockingQueue<String>();
        var args = new CopyOnWriteArrayList<JsonNode>();
        String session = late ? "local_late" : "local_merge";
        try (var agent = agent(server, session);
             var runtime = DuplexAgentTurnRuntime.attach(agent)) {
            var card = new ToolCard();
            card.setName("controlFan");
            card.setDescription("调节风速");
            card.setInputParams(Map.of("type", "object", "properties",
                    Map.of("speed", Map.of("type", "integer"))));
            var tool = new LocalFunction(card, input -> controlFan(input, args, entered, release, second));
            Runner.resourceMgr().addTool(tool, agent.getCard().getId());
            agent.getAbilityManager().add(card);
            runtime.setListener(events::offer);
            agent.configure(Map.of("mergeWaitMs", late ? 150 : 4000, "mergeWindowExtendMs", 0));
            String first = JSON.writeValueAsString(Map.of("query", "一档"));
            String next = JSON.writeValueAsString(Map.of("query", "两档"));
            assertEquals("first", runtime.startTurn(session, first, "first").turnId());
            take(events, "TURN_STARTED", "first");
            assertTrue(entered.await(6, TimeUnit.SECONDS), () -> events + " 请求 " + requests);
            runtime.startTurn(session, next, "next");
            take(events, "TURN_SUPERSEDED", "first");
            take(events, "TURN_STARTED", "next");
            assertTrue(second.await(6, TimeUnit.SECONDS), () -> events + " 请求 " + requests);
            if (!late) {
                release.countDown();
            }
            var foreground = take(events, "TURN_MERGED", "next");
            assertFalse(foreground.path("background").asBoolean());
            assertEquals("已完成操作3", foreground.at("/output/output").asText(), foreground::toString);
            take(events, "TURN_COMPLETED", "next");
            if (late) {
                release.countDown();
                var background = take(events, "TURN_MERGED", "first");
                assertTrue(background.path("background").asBoolean());
                assertEquals("已完成操作4", background.at("/output/output").asText());
                assertTrue(requests.get(3).toString().contains("风速1"), requests::toString);
            }
            assertEquals(late ? 4 : 3, requests.size(), requests::toString);
            assertTrue(requests.get(1).toString().contains("[INTERRUPT]两档"), requests::toString);
            var summary = requests.get(2).path("messages").findValuesAsText("content");
            assertTrue(summary.contains("风速2"), summary::toString);
            assertEquals(!late, summary.contains("风速1"), summary::toString);
            assertEquals(late, summary.stream().anyMatch(s -> s.contains("执行中")), summary::toString);
            assertEquals(2, args.size());
            assertEquals("first", args.get(0).path("_ojw_turn_id").asText());
            assertEquals("control-2", args.get(1).path("_ojw_host_tool_call_id").asText());
            assertFalse(runtime.cancelTurn("next"));
        } finally {
            release.countDown();
            server.stop(0);
        }
    }
}
