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
import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Base64;
import java.util.List;
import java.util.Map;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Function;

import static org.junit.jupiter.api.Assertions.*;

class DuplexVoiceRuntimeTest {
    private static final ObjectMapper JSON = new ObjectMapper();

    private static DuplexReActAgent agent(String name, String endpoint) {
        return agent(name, endpoint, false);
    }

    private static DuplexReActAgent agent(String name, String endpoint, boolean checkpoint) {
        ReActAgentConfig config = new ReActAgentConfig();
        config.configureModelClient("OpenAI", "test", endpoint, "text-model", false);
        AgentCard card = new AgentCard();
        card.setId(name);
        card.setName(name);
        card.setDescription("本地语音测试");
        var runtime = ReactRuntimeConfig.builder().reactConfig(config).systemPrompt("回答用户的问题")
                .enableSessionCheckpoint(checkpoint);
        return new DuplexReActAgent(card, runtime.build());
    }

    private static List<JsonNode> until(BlockingQueue<String> queue, String type) throws Exception {
        long deadline = System.nanoTime() + Duration.ofSeconds(10).toNanos();
        List<JsonNode> events = new ArrayList<>();
        while (true) {
            String event = queue.poll(Math.max(0, deadline - System.nanoTime()), TimeUnit.NANOSECONDS);
            assertNotNull(event, () -> "等待 " + type + " 超时，已收到 " + events);
            JsonNode item = JSON.readTree(event);
            events.add(item);
            String kind = item.path("type").asText();
            if (type.equals(kind)) {
                return events;
            }
            assertNotEquals("ERROR", kind, events::toString);
        }
    }

    private static void sendModelReply(HttpExchange exchange, String output) throws IOException {
        byte[] body = JSON.writeValueAsBytes(Map.of("choices",
                List.of(Map.of("message", Map.of("role", "assistant", "content", output)))));
        exchange.getResponseHeaders().set("Content-Type", "application/json");
        exchange.sendResponseHeaders(200, body.length);
        exchange.getResponseBody().write(body);
    }

    @Test
    void firstAudioAfterRestartUsesCommittedHistoryAndRejectedAudioIsNeverStored() throws Exception {
        var server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        var text = new LinkedBlockingQueue<JsonNode>();
        var voice = new LinkedBlockingQueue<JsonNode>();
        server.createContext("/chat/completions", exchange -> {
            try (exchange) {
                text.add(JSON.readTree(exchange.getRequestBody()));
                sendModelReply(exchange, "文字确认");
            }
        });
        server.createContext("/voice", exchange -> {
            try (exchange) {
                voice.add(JSON.readTree(exchange.getRequestBody()));
                sendModelReply(exchange, voice.size() == 1 ? "<tool_call>reject()</tool_call>" : "语音确认");
            }
        });
        server.start();
        String base = "http://127.0.0.1:" + server.getAddress().getPort();
        String id = "voice_history_restart";
        String sid = "voice-history";
        var config = new DuplexVoiceRuntime.Config(base + "/voice", "", "audio-model", "语音助手");
        config.includeHistoryInAudio = true;
        config.textFallbackOnAudioReject = false;
        try {
            try (var first = agent(id, base, true)) {
                Runner.runAgent(first, Map.of("query", "前一条文字"), sid, null);
            }
            try (var second = agent(id, base, true);
                 var runtime = DuplexVoiceRuntime.attach(second, sid, config)) {
                var events = new LinkedBlockingQueue<String>();
                runtime.setListener(events::add);
                runtime.start();
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("noise", "车外噪声", "");
                until(events, "REJECT");
                String initial = voice.element().path("messages").toString();
                assertTrue(initial.contains("前一条文字") && initial.contains("文字确认"));
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("real", "有效语音", "");
                until(events, "REPLY");
                runtime.stop();
            }
            try (var third = agent(id, base, true)) {
                Runner.runAgent(third, Map.of("query", "继续"), sid, null);
                assertEquals(2, text.size());
                assertEquals(List.of("回答用户的问题", "前一条文字", "文字确认", "有效语音", "语音确认", "继续"),
                        text.toArray(JsonNode[]::new)[1].path("messages").findValuesAsText("content"));
                third.releaseSession(sid);
            }
        } finally {
            server.stop(0);
        }
    }

    @Test
    void hostControlsAudioAndReceivesToolSummaryAndReply() throws Exception {
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        BlockingQueue<JsonNode> requests = new LinkedBlockingQueue<>();
        server.createContext("/voice", exchange -> {
            try (exchange) {
                JsonNode request = JSON.readTree(exchange.getRequestBody());
                requests.add(request);
                String output = switch (requests.size()) {
                    case 1 -> "<tool_call>setWindow(value=50)</tool_call>";
                    case 3 -> "<tool_call>reject()</tool_call>";
                    case 4 -> "文字回退成功";
                    default -> "收到";
                };
                sendModelReply(exchange, output);
            }
        });
        server.start();
        String base = "http://127.0.0.1:" + server.getAddress().getPort();
        DuplexReActAgent agent = agent("voice_tool_bridge", base);
        agent.configure(Map.of("enableSessionUaAtomicity", true));
        assertTrue(((com.openjiuwen.core.duplexagent.base.DuplexControllerConfig)
                agent.getConfig()).isEnableSessionUaAtomicity());
        AtomicInteger invocations = new AtomicInteger();
        AtomicReference<String> summaryInput = new AtomicReference<>();
        try (DuplexAgentTurnRuntime text = DuplexAgentTurnRuntime.attach(agent)) {
            ToolCard card = new ToolCard();
            card.setName("setWindow");
            card.setDescription("调节车窗");
            card.setInputParams(Map.of("type", "object", "properties",
                    Map.of("value", Map.of("type", "integer"))));
            LocalFunction tool = new LocalFunction(card, args -> {
                invocations.incrementAndGet();
                return Map.of("action", "setWindow", "value", args.get("value"));
            });
            Runner.resourceMgr().addTool(tool, agent.getCard().getId());
            agent.getAbilityManager().add(card);
            DuplexVoiceRuntime.Config config = new DuplexVoiceRuntime.Config(
                    base + "/voice", "", "audio-model", "处理车窗请求");
            config.fcUserTextPrefix = "主驾 ";
            config.toolCallConfigJson = "{\"allowedTools\":[\"setWindow\"]}";
            config.fcToolsJson = "[{\"type\":\"function\",\"function\":{\"name\":\"setWindow\"}}]";
            config.fcAnswerAfterTools = true;
            config.includeHistoryInAudio = true;
            config.textFallbackOnAudioReject = true;
            JniVoiceRuntime.setToolResultSummarizer(input -> {
                summaryInput.set(input);
                return "车窗已打开一半";
            });
            BlockingQueue<String> events = new LinkedBlockingQueue<>();
            try (DuplexVoiceRuntime runtime = DuplexVoiceRuntime.attach(agent, "voice-host", config)) {
                runtime.setListener(events::add);
                runtime.start();
                assertEquals("listening", runtime.state());
                runtime.onAsrSpeechStarted();
                runtime.pushAudio(new byte[7680], 16_000, 1);
                runtime.onVoiceState("interrupt");
                runtime.onAsrFinal("", "打开一半车窗", "");
                List<JsonNode> received = until(events, "REPLY");
                assertEquals("车窗已打开一半", received.get(received.size() - 1).path("text").asText(),
                        received::toString);
                assertEquals(1, invocations.get());
                assertTrue(summaryInput.get().contains("setWindow"));
                for (String kind : List.of("TOOL_CALL", "TOOL_RESULT", "TTS_STOP", "INTERRUPT", "TTS_SPEAK", "DVM_FEED_TEXT")) {
                    assertTrue(received.stream().anyMatch(e -> kind.equals(e.path("type").asText())),
                            received::toString);
                }
                assertEquals(1, requests.size(), "普通工具结果由宿主摘要，不再请求模型");
                JsonNode request = requests.element();
                assertEquals("audio-model", request.path("model").asText());
                JsonNode content = request.path("messages").get(1).path("content");
                assertTrue(content.get(0).path("text").asText().contains("打开一半车窗"));
                byte[] wav = Base64.getDecoder().decode(content.get(1).path("input_audio").path("data").asText());
                assertEquals("RIFF", new String(wav, 0, 4, StandardCharsets.US_ASCII));
                assertEquals(7680 + 44, wav.length);
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("u2", "继续", "");
                until(events, "REPLY");
                assertEquals(2, requests.size());
                assertTrue(requests.toArray(JsonNode[]::new)[1].path("messages").toString()
                        .contains("车窗已打开一半"));
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("u3", "再试一次", "");
                var fallbackEvents = until(events, "REPLY");
                assertEquals("文字回退成功",
                        fallbackEvents.get(fallbackEvents.size() - 1).path("text").asText());
                assertEquals(4, requests.size());
                assertFalse(requests.toArray(JsonNode[]::new)[3].toString().contains("input_audio"));
                runtime.stop();
                assertEquals("idle", runtime.state());
            }
        } finally {
            JniVoiceRuntime.setToolResultSummarizer(null);
            agent.close();
            server.stop(0);
        }
    }

    @Test
    void callbacksStayWithTheRuntimeAndAsrRejectSkipsTheModel() throws Exception {
        String unused = "http://127.0.0.1:1";
        DuplexReActAgent agent = agent("voice_isolation", unused);
        DuplexVoiceRuntime.Config config = new DuplexVoiceRuntime.Config(unused, "", "audio", "测试");
        BlockingQueue<String> first = new LinkedBlockingQueue<>();
        BlockingQueue<String> second = new LinkedBlockingQueue<>();
        try (DuplexVoiceRuntime one = DuplexVoiceRuntime.attach(agent, "one", config);
             DuplexVoiceRuntime two = DuplexVoiceRuntime.attach(agent, "two", config)) {
            one.setListener(first::add);
            two.setListener(second::add);
            one.start();
            two.start();
            until(first, "STATE");
            until(second, "STATE");
            one.onAsrFinal("u", "", "reject");
            assertTrue(until(first, "REJECT").stream().noneMatch(e -> e.path("type").asText().startsWith("TTS")));
            assertTrue(second.isEmpty());
            two.onVoiceState("speak");
            assertEquals("speaking", two.state());
            assertEquals("speaking", until(second, "STATE").get(0).path("state").asText());
            one.close();
            assertThrows(IllegalStateException.class, one::state);
        } finally {
            agent.close();
        }
    }

    @Test
    void rejectedBargeInResumesThePendingAnswerWithoutRepeatingInference() throws Exception {
        verifyOverlappingSpeech(Interruption.NOISE);
    }

    @Test
    void acceptedBargeInCommitsItsPlanOnceAndDiscardsThePreviousAnswer() throws Exception {
        verifyOverlappingSpeech(Interruption.COMMAND);
    }

    private enum Interruption { NOISE, COMMAND }

    private static void registerFan(DuplexReActAgent agent, Function<Map<String, Object>, Object> action) {
        ToolCard card = new ToolCard();
        card.setName("setFan");
        card.setDescription("调节风速");
        card.setInputParams(Map.of("type", "object", "properties",
                Map.of("speed", Map.of("type", "integer"))));
        Runner.resourceMgr().addTool(new LocalFunction(card, action), agent.getCard().getId());
        agent.getAbilityManager().add(card);
    }

    private static boolean waitForRelease(CountDownLatch entered, CountDownLatch release) {
        entered.countDown();
        try {
            return release.await(15, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return false;
        }
    }

    private static void verifyOverlappingSpeech(Interruption interruption) throws Exception {
        boolean noise = interruption == Interruption.NOISE;
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        var handlers = Executors.newFixedThreadPool(2);
        server.setExecutor(handlers);
        var entered = new CountDownLatch(1);
        var release = new CountDownLatch(1);
        var requests = new LinkedBlockingQueue<JsonNode>();
        server.createContext("/overlap", exchange -> {
            try (exchange) {
                requests.add(JSON.readTree(exchange.getRequestBody()));
                int seq = requests.size();
                if (seq == 1 && !waitForRelease(entered, release)) {
                    return;
                }
                String output = switch (seq) {
                    case 1 -> "上一轮回答";
                    case 2 -> noise ? "<tool_call>reject()</tool_call>" : "<tool_call>setFan(speed=3)</tool_call>";
                    default -> "下一轮回答";
                };
                sendModelReply(exchange, output);
            }
        });
        server.start();
        String base = "http://127.0.0.1:" + server.getAddress().getPort();
        DuplexReActAgent agent = agent("voice_barge_" + interruption, base);
        var config = new DuplexVoiceRuntime.Config(base + "/overlap", "", "audio", "处理语音请求");
        config.fcAnswerAfterTools = true;
        config.fcToolsJson = "[{\"type\":\"function\",\"function\":{\"name\":\"setFan\"}}]";
        config.toolCallConfigJson = "{\"allowedTools\":[\"setFan\"]}";
        BlockingQueue<String> events = new LinkedBlockingQueue<>();
        AtomicInteger toolCalls = new AtomicInteger();
        String session = "voice-barge-" + interruption;
        try (DuplexAgentTurnRuntime text = DuplexAgentTurnRuntime.attach(agent)) {
            registerFan(agent, args -> {
                toolCalls.incrementAndGet();
                return Map.of("action", "setFan", "speed", args.get("speed"));
            });
            JniVoiceRuntime.setToolResultSummarizer(input -> "风速已调到三档");
            try (DuplexVoiceRuntime runtime = DuplexVoiceRuntime.attach(agent, session, config)) {
                runtime.setListener(events::add);
                runtime.start();
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("first", "原请求", "");
                assertTrue(entered.await(5, TimeUnit.SECONDS), events::toString);
                runtime.onVoiceState("interrupt");
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("second", noise ? "噪声" : "风速三档", "");
                if (noise) {
                    List<JsonNode> rejected = until(events, "REJECT");
                    assertTrue(rejected.stream().noneMatch(e -> e.path("type").asText().startsWith("TTS")),
                            rejected::toString);
                    release.countDown();
                }
                List<JsonNode> completed = until(events, "REPLY");
                String expected = noise ? "上一轮回答" : "风速已调到三档";
                assertEquals(expected, completed.get(completed.size() - 1).path("text").asText());
                assertEquals(1, completed.stream().filter(e -> e.path("type").asText().equals("TTS_SPEAK")).count());
                assertEquals(noise ? 0 : 1, toolCalls.get());
                assertEquals(2, requests.size());
                release.countDown();
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("third", "继续", "");
                var followUp = until(events, "REPLY");
                assertEquals("下一轮回答", followUp.get(followUp.size() - 1).path("text").asText());
                assertEquals(3, requests.size());
                String history = requests.toArray(JsonNode[]::new)[2].path("messages").toString();
                assertTrue(history.contains(expected));
                assertFalse(history.contains(noise ? "噪声" : "上一轮回答"));
                assertFalse(history.contains("__VOICE_REJECT__"));
                assertEquals(noise ? 0 : 1, toolCalls.get());
            }
        } finally {
            release.countDown();
            JniVoiceRuntime.setToolResultSummarizer(null);
            agent.close();
            server.stop(0);
            handlers.shutdownNow();
        }
    }

    @Test
    void acceptingANewToolMergesBothResultsIntoOneSpokenAnswer() throws Exception {
        verifyToolHandoff(ToolHandoff.MERGED);
    }

    @Test
    void lateResultUsesOnlyItsOwnTemplateAndDoesNotStopForegroundSpeech() throws Exception {
        verifyToolHandoff(ToolHandoff.LATE);
    }

    @Test
    void lateResultStartsOneMoreTextInferenceWhenTemplatesAreOff() throws Exception {
        verifyToolHandoff(ToolHandoff.LATE_MODEL);
    }

    @Test
    void rejectedBargeInLeavesThePendingToolWithItsOriginalTurn() throws Exception {
        verifyToolHandoff(ToolHandoff.REJECTED);
    }

    private enum ToolHandoff { MERGED, LATE, LATE_MODEL, REJECTED }

    private static HttpServer handoffModel(ToolHandoff handoff, AtomicInteger modelCalls,
                                           BlockingQueue<JsonNode> textInputs) throws IOException {
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/merge", exchange -> {
            try (exchange) {
                JsonNode messages = JSON.readTree(exchange.getRequestBody()).path("messages");
                int speed = modelCalls.incrementAndGet() + 1;
                if (speed > 3) {
                    textInputs.add(messages.get(messages.size() - 1).path("content"));
                    sendModelReply(exchange, speed == 4 ? "风速三档" : "补报二档");
                    return;
                }
                String output = handoff == ToolHandoff.REJECTED && speed == 3
                        ? "<tool_call>reject()</tool_call>"
                        : "<tool_call>setFan(speed=" + speed + ")</tool_call>";
                sendModelReply(exchange, output);
            }
        });
        server.start();
        return server;
    }

    private static void registerBlockingFan(DuplexReActAgent agent, AtomicInteger invocations,
                                            CountDownLatch firstEntered, CountDownLatch release) {
        registerFan(agent, args -> {
            if (invocations.incrementAndGet() == 1 && !waitForRelease(firstEntered, release)) {
                String error = Thread.currentThread().isInterrupted() ? "工具被中断" : "等待测试释放工具超时";
                return Map.of("error", error);
            }
            return Map.of("action", "setFan", "speed", args.get("speed"));
        });
    }

    private static void verifyToolHandoff(ToolHandoff handoff) throws Exception {
        var modelCalls = new AtomicInteger();
        var textInputs = new LinkedBlockingQueue<JsonNode>();
        var server = handoffModel(handoff, modelCalls, textInputs);
        boolean late = handoff == ToolHandoff.LATE || handoff == ToolHandoff.LATE_MODEL;
        boolean template = handoff != ToolHandoff.LATE_MODEL;
        String base = "http://127.0.0.1:" + server.getAddress().getPort();
        var agent = agent("voice_merge_" + handoff, base);
        var config = new DuplexVoiceRuntime.Config(base + "/merge", "", "audio", "处理语音请求");
        config.fcAnswerAfterTools = template;
        config.mergeWindowMs = late ? 120 : 3000;
        config.mergeExtendMs = 0;
        config.fcToolsJson = "[{\"type\":\"function\",\"function\":{\"name\":\"setFan\"}}]";
        config.toolCallConfigJson = "{\"allowedTools\":[\"setFan\"]}";
        var firstEntered = new CountDownLatch(1);
        var release = new CountDownLatch(1);
        var events = new LinkedBlockingQueue<String>();
        var summaries = new LinkedBlockingQueue<String>();
        var summariesUsed = new AtomicInteger();
        var invocations = new AtomicInteger();
        try (DuplexAgentTurnRuntime text = DuplexAgentTurnRuntime.attach(agent)) {
            registerBlockingFan(agent, invocations, firstEntered, release);
            JniVoiceRuntime.setToolResultSummarizer(input -> {
                summaries.add(input);
                int count = summariesUsed.incrementAndGet();
                if (handoff == ToolHandoff.REJECTED) return "风速二档";
                return count == 1 ? "风速三档" : "补报二档";
            });
            try (var runtime = DuplexVoiceRuntime.attach(agent, "voice-merge-" + handoff, config)) {
                runtime.setListener(events::add);
                runtime.start();
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("one", "调到二档", "");
                assertTrue(firstEntered.await(5, TimeUnit.SECONDS), events::toString);
                runtime.pushAudio(new byte[7680]);
                boolean rejected = handoff == ToolHandoff.REJECTED;
                runtime.onAsrFinal("two", rejected ? "噪声" : "再调到三档", "");
                var before = until(events, rejected ? "REJECT" : "TOOL_RESULT");
                var firstCall = before.stream()
                        .filter(e -> "TOOL_CALL".equals(e.path("type").asText())).findFirst().orElseThrow();
                var second = before.get(before.size() - 1);
                assertNotEquals(firstCall.path("turnId"), second.path("turnId"), before::toString);
                if (!rejected) {
                    assertEquals(3, speedIn(second.path("results").get(0)), before::toString);
                }
                if (handoff == ToolHandoff.MERGED) {
                    assertNull(summaries.poll(150, TimeUnit.MILLISECONDS), "合并窗内不能提前播报");
                }
                if (!late) {
                    release.countDown();
                }
                assertToolReply(handoff, rejected ? firstCall : second, until(events, "REPLY"), summaries);
                if (late) {
                    release.countDown();
                    assertLateToolReply(handoff, firstCall, second, events, summaries, textInputs);
                }
                assertTrue(summaries.isEmpty(), summaries::toString);
                assertHandoffCounts(handoff, summariesUsed.get(), invocations.get(), modelCalls.get());
            }
        } finally {
            release.countDown();
            JniVoiceRuntime.setToolResultSummarizer(null);
            agent.close();
            server.stop(0);
        }
    }

    private static void assertLateToolReply(ToolHandoff handoff, JsonNode firstCall, JsonNode second,
                                            BlockingQueue<String> events, BlockingQueue<String> summaries,
                                            BlockingQueue<JsonNode> textInputs) throws Exception {
        var result = until(events, "TOOL_RESULT");
        var tool = result.get(result.size() - 1);
        assertEquals(2, speedIn(tool.path("results").get(0)));
        var after = until(events, "REPLY");
        var reply = after.get(after.size() - 1);
        assertEquals(firstCall.path("turnId"), reply.path("turnId"));
        assertEquals("补报二档", reply.path("text").asText(), after::toString);
        assertEquals(1, after.stream().filter(e -> e.path("type").asText().equals("TTS_SPEAK")).count());
        assertTrue(after.stream().noneMatch(e ->
                java.util.Set.of("INTERRUPT", "TTS_STOP", "TOOL_CALL").contains(e.path("type").asText())));
        if (handoff == ToolHandoff.LATE_MODEL) {
            assertEquals(2, textInputs.size());
            assertTrue(textInputs.remove().asText().contains(second.at("/results/0/call_id").asText()));
            assertTrue(textInputs.remove().asText().contains(tool.at("/results/0/call_id").asText()));
            return;
        }
        var batch = JSON.readTree(summaries.remove());
        assertEquals(1, batch.size(), batch::toString);
        assertEquals(tool.path("results").get(0), batch.get(0));
    }

    private static void assertHandoffCounts(ToolHandoff handoff, int summariesUsed, int invocations, int modelCalls) {
        int expectedSummaries = switch (handoff) {
            case MERGED, REJECTED -> 1;
            case LATE -> 2;
            case LATE_MODEL -> 0;
        };
        assertEquals(expectedSummaries, summariesUsed);
        assertEquals(handoff == ToolHandoff.REJECTED ? 1 : 2, invocations);
        assertEquals(handoff == ToolHandoff.LATE_MODEL ? 4 : 2, modelCalls);
    }

    private static void assertToolReply(ToolHandoff handoff, JsonNode owner, List<JsonNode> after,
                                        BlockingQueue<String> summaries) throws Exception {
        boolean rejected = handoff == ToolHandoff.REJECTED;
        var reply = after.get(after.size() - 1);
        assertEquals(owner.path("turnId"), reply.path("turnId"), after::toString);
        assertEquals(rejected ? "风速二档" : "风速三档", reply.path("text").asText());
        assertEquals(1, after.stream().filter(e -> e.path("type").asText().equals("TTS_SPEAK")).count());
        if (handoff == ToolHandoff.LATE_MODEL) {
            assertTrue(summaries.isEmpty());
            return;
        }
        assertEquals(1, summaries.size(), summaries::toString);
        JsonNode results = JSON.readTree(summaries.remove());
        if (handoff == ToolHandoff.MERGED) {
            assertEquals(2, results.size(), results::toString);
            assertNotEquals(results.get(0).path("call_id"), results.get(1).path("call_id"));
            assertEquals(java.util.Set.of(2, 3),
                    java.util.Set.of(speedIn(results.get(0)), speedIn(results.get(1))));
        } else {
            assertEquals(1, results.size(), results::toString);
            assertEquals(rejected ? 2 : 3, speedIn(results.get(0)), results::toString);
        }
    }

    @Test
    void oneInputWithTwoToolsDeliversEachSealedBatchWithoutWaitingForAllTools() throws Exception {
        var server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        var requests = new AtomicInteger();
        server.createContext("/two", exchange -> {
            try (exchange) {
                JSON.readTree(exchange.getRequestBody());
                requests.incrementAndGet();
                sendModelReply(exchange, "<tool_call>setFan(speed=2)</tool_call>\n<tool_call>setFan(speed=3)</tool_call>");
            }
        });
        server.start();
        String base = "http://127.0.0.1:" + server.getAddress().getPort();
        var config = new DuplexVoiceRuntime.Config(base + "/two", "", "audio", "处理语音请求");
        config.fcAnswerAfterTools = true;
        config.mergeWindowMs = 200;
        config.mergeExtendMs = 0;
        var release = new CountDownLatch(1);
        var blocked = new CountDownLatch(1);
        var tools = new AtomicInteger();
        var events = new LinkedBlockingQueue<String>();
        var batches = new LinkedBlockingQueue<String>();
        try (var agent = agent("voice_two_tools", base);
             var text = DuplexAgentTurnRuntime.attach(agent)) {
            registerFan(agent, args -> {
                if (tools.incrementAndGet() == 2 && !waitForRelease(blocked, release)) {
                    return Map.of("error", "等待测试释放工具超时");
                }
                return Map.of("action", "setFan", "speed", args.get("speed"));
            });
            JniVoiceRuntime.setToolResultSummarizer(raw -> {
                batches.add(raw);
                return "回执" + batches.size();
            });
            try (var runtime = DuplexVoiceRuntime.attach(agent, "two-tools", config)) {
                runtime.setListener(events::add);
                runtime.start();
                runtime.pushAudio(new byte[7680]);
                runtime.onAsrFinal("two", "设置风速", "");
                assertTrue(blocked.await(6, TimeUnit.SECONDS), events::toString);
                var first = until(events, "REPLY");
                assertEquals("回执1", first.get(first.size() - 1).path("text").asText());
                release.countDown();
                var next = until(events, "REPLY");
                assertEquals("回执2", next.get(next.size() - 1).path("text").asText());
                assertEquals(first.get(first.size() - 1).path("turnId"), next.get(next.size() - 1).path("turnId"));
                assertEquals(2, batches.size());
                var a = JSON.readTree(batches.remove());
                var b = JSON.readTree(batches.remove());
                assertEquals(1, a.size());
                assertEquals(1, b.size());
                assertNotEquals(a.get(0).path("call_id"), b.get(0).path("call_id"));
                assertEquals(java.util.Set.of(2, 3), java.util.Set.of(speedIn(a.get(0)), speedIn(b.get(0))));
                assertEquals(1, requests.get());
            } finally {
                release.countDown();
            }
        } finally {
            JniVoiceRuntime.setToolResultSummarizer(null);
            server.stop(0);
        }
    }

    private static int speedIn(JsonNode result) throws Exception {
        assertEquals("setFan", result.path("name").asText(), result::toString);
        return JSON.readTree(result.path("output").asText()).path("speed").asInt();
    }
}
