/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */
package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.checkpointer.Checkpointer;
import com.openjiuwen.core.runner.RunnerConfig;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.spi.store.BaseKVStore;
import com.openjiuwen.spi.store.KVStorePipeline;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

class DuplexCheckpointTest {
    private static final ObjectMapper JSON = new ObjectMapper();
    private static final String ID = "duplex-checkpoint-test";
    private static final String SESSION = "dialogue";
    private final String clientId = "local-" + UUID.randomUUID();
    private final LinkedBlockingQueue<String> requests = new LinkedBlockingQueue<>();

    private void register() {
        JniModelProvider.register(clientId, input -> {
            requests.add(input);
            return "{\"role\":\"assistant\",\"content\":\"收到\",\"finish_reason\":\"stop\"}";
        });
    }

    private DuplexReActAgent create(boolean enabled) {
        var client = ModelClientConfig.builder().clientId(clientId).clientProvider("Custom")
                .apiKey("").apiBase("").timeout(10).build();
        var react = ReActAgentConfig.builder().modelName("local").modelProvider("Custom")
                .modelClientConfig(client).build();
        var config = ReactRuntimeConfig.builder().agentId(ID).reactConfig(react).systemPrompt("指令");
        if (enabled) {
            config.enableSessionCheckpoint(true);
        }
        var card = AgentCard.builder().id(ID).name(ID).description("测试").build();
        return new DuplexReActAgent(card, config.build());
    }

    private void turn(DuplexReActAgent agent, String query, String... expected) throws Exception {
        var answer = Runner.runAgent(agent, Map.of("query", query), SESSION, null);
        assertEquals("收到", JSON.valueToTree(answer).path("output").asText(), answer::toString);
        String request = requests.poll(2, TimeUnit.SECONDS);
        assertNotNull(request);
        assertEquals(List.of(expected), JSON.readTree(request).path("messages").findValuesAsText("content"));
        assertTrue(requests.isEmpty());
    }

    private static final class InstanceStore implements Checkpointer {
        final Map<String,Object> rows = new ConcurrentHashMap<>();
        @Override public void save(String key, Object state) { rows.put(key, state); }
        @Override public Object recover(String key) { return rows.get(key); }
        @Override public void clear(String key) { rows.remove(key); }
    }

    @Test
    void instanceStoreResolvesLateTextWithoutChangingPersistedRows() throws Exception {
        register();
        var store = new InstanceStore();
        DuplexReActAgent.UserText late = (scope, user) -> {
            assertEquals(SESSION, scope.sessionId());
            assertEquals("U", user.role());
            return "原文".equals(user.content()) ? "迟到转写" : " ";
        };
        try (var first = create(false).forSessions(50, 0).withHistoryStore(store, late);
             var other = create(false).withHistoryStore(store, late)) {
            turn(first, "原文", "指令", "迟到转写");
            assertThrows(IllegalStateException.class, () -> first.withHistoryStore(store, late));
            assertThrows(IllegalStateException.class, () -> other.releaseSession(SESSION));
        }
        assertEquals(1, store.rows.size());
        assertFalse(store.rows.values().iterator().next().toString().contains("迟到转写"));
        try (var isolated = create(false).withHistoryStore(new InstanceStore(), late)) {
            turn(isolated, "独立", "指令", "独立");
        }
        try (var second = create(false).withHistoryStore(store, (scope, user) -> null)) {
            turn(second, "下一轮", "指令", "原文", "收到", "下一轮");
            second.releaseSession(SESSION);
            assertTrue(store.rows.isEmpty());
        }
    }

    private void verifyMemoryStore() throws Exception {
        register();
        try (var first = create(true); var competitor = create(true)) {
            turn(first, "第一轮", "指令", "第一轮");
            assertThrows(IllegalStateException.class, () -> competitor.releaseSession(SESSION));
        }
        try (var disabled = create(false)) {
            turn(disabled, "独立对话", "指令", "独立对话");
        }
        try (var second = create(true)) {
            turn(second, "第二轮", "指令", "第一轮", "收到", "第二轮");
            second.releaseSession(SESSION);
            second.releaseSession(SESSION);
            turn(second, "新对话", "指令", "新对话");
            second.releaseSession(SESSION);
        }
    }

    @Test
    void independentAgentsOnlyResumeWhenEnabled(@TempDir Path dir) throws Exception {
        runProbe(dir, "memory");
    }

    @Test
    void sqliteSurvivesJvmRestartAndExplicitRelease(@TempDir Path dir) throws Exception {
        for (String operation : List.of("save", "resume", "verify-clear")) {
            runProbe(dir, operation);
        }
    }

    @Test
    void lostJavaStoreAcknowledgementDoesNotLeakPendingExceptions(@TempDir Path dir) throws Exception {
        runProbe(dir, "java-store");
    }

    private static void runProbe(Path dir, String operation) throws Exception {
        Path log = dir.resolve(operation + ".log");
        String java = Path.of(System.getProperty("java.home"), "bin", "java").toString();
        Process child = new ProcessBuilder(java, "-Xcheck:jni", "-cp", System.getProperty("java.class.path"),
                CheckpointProbe.class.getName(), dir.resolve("duplex.db").toString(), operation)
                .redirectErrorStream(true).redirectOutput(log.toFile()).start();
        try {
            assertTrue(child.waitFor(40, TimeUnit.SECONDS), operation);
            String output = Files.readString(log);
            assertEquals(0, child.exitValue(), output);
            assertFalse(output.contains("JNI call made with exception pending"), output);
        } finally {
            if (child.isAlive()) {
                child.destroyForcibly().waitFor();
            }
        }
    }

    // 默认后端和模型回调都是进程级配置。使用独立 JVM 避免污染其他用例或误命中内存缓存。
    public static final class CheckpointProbe {
        public static void main(String[] args) throws Exception {
            if ("memory".equals(args[1])) {
                new DuplexCheckpointTest().verifyMemoryStore();
                return;
            }
            if ("java-store".equals(args[1])) {
                verifyJavaStore();
                return;
            }
            Runner.setConfig(RunnerConfig.builder().distributedMode(false)
                    .checkpointerConfig(Map.of("type", "persistence",
                            "conf", Map.of("db_type", "sqlite", "db_path", args[0]))).build());
            Runner.start();
            var probe = new DuplexCheckpointTest();
            probe.register();
            try (var agent = probe.create(true)) {
                switch (args[1]) {
                    case "save" -> probe.turn(agent, "保存", "指令", "保存");
                    case "resume" -> {
                        probe.turn(agent, "恢复", "指令", "保存", "收到", "恢复");
                        agent.releaseSession(SESSION);
                    }
                    case "verify-clear" -> probe.turn(agent, "清空后", "指令", "清空后");
                    default -> throw new IllegalArgumentException(args[1]);
                }
            }
        }

        private static void verifyJavaStore() throws Exception {
            var store = new LostAckStore();
            JniCheckpointer.setDefault(store);
            var probe = new DuplexCheckpointTest();
            probe.register();
            try (var agent = probe.create(true)) {
                probe.turn(agent, "保存", "指令", "保存");
            }
            assertEquals(1, store.writes.get());
            try (var agent = probe.create(true)) {
                probe.turn(agent, "续聊", "指令", "保存", "收到", "续聊");
            }
            assertEquals(2, store.writes.get());
            try (var clean = probe.create(true)) {
                clean.releaseSession(SESSION);
            }
            assertTrue(store.records.isEmpty());
        }
    }

    // 模拟写入生效后回调抛异常。内核应读回检查点确认结果，避免重复写入。
    private static final class LostAckStore extends BaseKVStore {
        private final Map<String, Object> records = new ConcurrentHashMap<>();
        private final AtomicInteger writes = new AtomicInteger();

        @Override
        public void set(String key, Object value) {
            records.put(key, value);
            if (writes.incrementAndGet() == 1) {
                throw new IllegalStateException("ack lost");
            }
        }

        @Override
        public Object get(String key) {
            return records.get(key);
        }

        @Override
        public void delete(String key) {
            records.remove(key);
        }

        @Override
        public boolean exists(String key) {
            return records.containsKey(key);
        }

        @Override
        public boolean exclusiveSet(String key, Object value, Integer ttl) {
            throw new UnsupportedOperationException();
        }

        @Override
        public Map<String, Object> getByPrefix(String prefix) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void deleteByPrefix(String prefix, Integer count) {
            throw new UnsupportedOperationException();
        }

        @Override
        public List<Object> mget(List<String> keys) {
            throw new UnsupportedOperationException();
        }

        @Override
        public int batchDelete(List<String> keys, Integer count) {
            throw new UnsupportedOperationException();
        }

        @Override
        public KVStorePipeline pipeline() {
            throw new UnsupportedOperationException();
        }
    }
}
