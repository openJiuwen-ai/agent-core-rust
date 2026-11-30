package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.memory.LongTermMemory;
import com.openjiuwen.core.singleagent.rail.ReActAgentMemoryRail;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import java.nio.file.Path;
import java.time.Instant;
import java.util.Arrays;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 覆盖跨 JNI 前的参数校验，以及无需外部模型服务的真实原生读写。 */
class LongTermMemoryApiTest {
    @Test
    void construction_requires_an_explicit_store_and_extraction_model() {
        assertThrows(IllegalArgumentException.class, () -> LongTermMemory.builder().build());
        assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().sqlitePath("  ").build());
        assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().sqlitePath("memory.sqlite").build());

        ModelClientConfig client = ModelClientConfig.builder()
                .clientProvider("openai").apiBase("http://127.0.0.1:1/v1")
                .apiKey("test-secret").build();
        ModelRequestConfig request = ModelRequestConfig.builder().modelName("test-model").build();
        assertThrows(IllegalArgumentException.class, () -> LongTermMemory.builder().model(null, request));
        assertThrows(IllegalArgumentException.class, () -> LongTermMemory.builder().model(client, null));
        assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().model(client, request).sqlitePath(null).build());
    }

    @Test
    void in_memory_backend_is_a_supported_preset_but_still_requires_a_model() {
        assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().inMemory().build());
        assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.fromJson("{}", "{}", "{\"backend\":\"unknown\"}"));
    }

    @Test
    void invalid_embedding_configuration_fails_without_initializing_native_memory() {
        assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().embedding(null, "http://localhost/v1", "test-secret", 16));
        assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().embedding("vector", " ", "test-secret", 16));
        for (int dimension : new int[] {0, -1}) {
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class,
                    () -> LongTermMemory.builder().embedding("vector", "http://localhost/v1", "test-secret", dimension));
            assertFalse(error.getMessage().contains("test-secret"));
        }
    }

    @Test
    void malformed_json_is_rejected_without_exposing_credentials() {
        for (String invalid : new String[] {null, "null", "[]", "7", "{\"api_key\":\"test-secret\","}) {
            assertRedacted(() -> LongTermMemory.fromJson(invalid, "{}", "{}"));
            assertRedacted(() -> LongTermMemory.fromJson("{}", invalid, "{}"));
            assertRedacted(() -> LongTermMemory.fromJson("{}", "{}", invalid));
        }
        for (String invalidMemory : new String[] {"{}", "{\"sqlite_path\":null}",
                "{\"sqlite_path\":7}", "{\"sqlite_path\":\"  \"}"}) {
            assertRedacted(() -> LongTermMemory.fromJson("{}", "{}", invalidMemory));
        }
    }

    @Test
    void a_memory_rail_requires_an_explicit_memory_object() {
        assertThrows(IllegalArgumentException.class, () -> new ReActAgentMemoryRail(null, "scope"));
        assertThrows(IllegalArgumentException.class,
                () -> new ReActAgentMemoryRail(null, "scope", java.util.Map.of()));
    }

    @Test
    void a_memory_rail_requires_an_explicit_scope() {
        LongTermMemory memory = null;
        for (String scope : new String[] {null, "", "  "}) {
            String candidateScope = scope;
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class,
                    () -> new ReActAgentMemoryRail(memory, candidateScope));
            assertTrue(error.getMessage().contains("scopeId"));
        }
    }

    @Test
    void sqlite_path_switches_back_from_the_in_memory_backend() {
        IllegalArgumentException error = assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().inMemory().sqlitePath(null).build());
        assertTrue(error.getMessage().contains("sqlitePath"));
        error = assertThrows(IllegalArgumentException.class,
                () -> LongTermMemory.builder().sqlitePath("memory.sqlite").inMemory().build());
        assertTrue(error.getMessage().contains("model"));
    }

    @Test
    void invalid_search_pagination_and_message_limits_fail_before_native_loading() throws Exception {
        LongTermMemory memory = unbackedMemory();
        for (int limit : new int[] {-1, 0, 1001}) {
            assertThrows(IllegalArgumentException.class,
                    () -> memory.searchUserMemory("query", "user", "scope", limit, 0));
            assertThrows(IllegalArgumentException.class,
                    () -> memory.searchHistorySummary("query", "user", "scope", limit, 0));
            assertThrows(IllegalArgumentException.class,
                    () -> memory.recentMessages("user", "scope", "session", limit));
            assertThrows(IllegalArgumentException.class,
                    () -> memory.listMemories("user", "scope", limit, 1, null));
        }
        for (double threshold : new double[] {Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY}) {
            assertThrows(IllegalArgumentException.class,
                    () -> memory.searchUserMemory("query", "user", "scope", 10, threshold));
            assertThrows(IllegalArgumentException.class,
                    () -> memory.searchHistorySummary("query", "user", "scope", 10, threshold));
        }
        for (int page : new int[] {-1, 0}) {
            assertThrows(IllegalArgumentException.class,
                    () -> memory.listMemories("user", "scope", 10, page, null));
        }
    }

    @Test
    void malformed_messages_and_negative_history_count_are_rejected_before_native_loading() throws Exception {
        LongTermMemory memory = unbackedMemory();
        List<Map<String, Object>> valid = List.of(Map.of("role", "user", "content", "hello"));
        assertThrows(IllegalArgumentException.class,
                () -> memory.addMessages(new LongTermMemory.AddMessagesSpec(valid, null, "user", "scope", "session", null, false, -1)));
        List<List<Map<String, Object>>> invalidBatches = Arrays.asList(null,
                Arrays.asList((Map<String, Object>) null), List.of(Map.of()),
                List.of(Map.of("role", 7)), List.of(Map.of("role", "user", "name", 7)),
                List.of(Map.of("role", "assistant", "tool_calls", List.of(7))),
                List.of(Map.of("role", "assistant", "tool_calls", List.of(Map.of("index", -1)))));
        for (List<Map<String, Object>> messages : invalidBatches) {
            assertThrows(IllegalArgumentException.class,
                    () -> memory.addMessages(new LongTermMemory.AddMessagesSpec(messages, null, "user", "scope", "session", null, false, 0)));
        }
    }

    @Test
    void invalid_identifiers_are_rejected_before_native_loading() throws Exception {
        LongTermMemory memory = unbackedMemory();
        for (String scope : new String[] {null, "", " ", "bad/scope", "x".repeat(129)}) {
            assertThrows(IllegalArgumentException.class,
                    () -> memory.searchUserMemory("query", "user", scope, 10, 0));
            assertThrows(IllegalArgumentException.class,
                    () -> memory.searchHistorySummary("query", "user", scope, 10, 0));
            assertThrows(IllegalArgumentException.class, () -> memory.getScopeConfig(scope));
        }
        assertThrows(IllegalArgumentException.class,
                () -> memory.recentMessages("user", "scope", " ", 10));
        assertThrows(IllegalArgumentException.class, () -> memory.getVariables(null, "scope", null));
    }

    @Test
    void closed_state_takes_precedence_over_parameter_validation() throws Exception {
        LongTermMemory memory = unbackedMemory();
        var closed = LongTermMemory.class.getDeclaredField("closed");
        closed.setAccessible(true);
        closed.setBoolean(memory, true);
        assertThrows(IllegalStateException.class,
                () -> memory.searchUserMemory("query", "user", "scope", 0, Double.NaN));
        assertThrows(IllegalStateException.class,
                () -> memory.listMemories("user", "scope", 0, 0, null));
        assertThrows(IllegalStateException.class,
                () -> memory.addMessages(new LongTermMemory.AddMessagesSpec(null, null, "user", "scope", "session", null, false, -1)));
    }

    @Test
    void in_memory_messages_round_trip_in_order_and_stay_isolated() {
        try (LongTermMemory memory = nativeBuilder().inMemory().build()) {
            Instant start = Instant.parse("2026-10-31T00:00:00Z");
            addMessage(memory, new ScopeKey("user", "scope", "session"), "first", start);
            addMessage(memory, new ScopeKey("user", "scope", "session"), "second", start.plusSeconds(1));
            addMessage(memory, new ScopeKey("user", "scope", "other-session"), "isolated", start);
            addMessage(memory, new ScopeKey("other-user", "scope", "session"), "other-user", start);
            addMessage(memory, new ScopeKey("user", "other-scope", "session"), "other-scope", start);
            List<Map<String, Object>> messages = memory.recentMessages("user", "scope", "session", 10);
            assertEquals(List.of("first", "second"),
                    messages.stream().map(message -> message.get("content")).toList());
            assertEquals("second", memory.recentMessages("user", "scope", "session", 1).get(0).get("content"));
            memory.deleteMessages("user", "scope");
            assertTrue(memory.recentMessages("user", "scope", "session", 10).isEmpty());
            assertTrue(memory.recentMessages("user", "scope", "other-session", 10).isEmpty());
            assertEquals(1, memory.recentMessages("other-user", "scope", "session", 10).size());
            assertEquals(1, memory.recentMessages("user", "other-scope", "session", 10).size());
        }
    }

    @Test
    void native_management_operations_and_scope_config_round_trip() {
        LongTermMemory memory = nativeBuilder().inMemory().build();
        try (memory) {
            assertEquals(0, memory.userMemoryTotal("user", "scope"));
            assertTrue(memory.listMemories("user", "scope", 10, 1, null).isEmpty());
            assertTrue(memory.searchUserMemory("query", "user", "scope", 10, 0).isEmpty());
            assertTrue(memory.searchHistorySummary("query", "user", "scope", 10, 0).isEmpty());
            assertTrue(memory.getVariables("user", "scope", null).isEmpty());
            memory.updateVariables("user", "scope", Map.of("absent", "not-inserted"));
            Map<String, Object> absent = memory.getVariables("user", "scope", List.of("absent"));
            assertTrue(absent.containsKey("absent"));
            assertNull(absent.get("absent"));
            assertTrue(memory.getVariables("user", "scope", null).isEmpty());
            memory.deleteVariables("user", "scope", List.of("absent"));
            memory.deleteMemory("missing", "user", "scope");
            memory.updateMemory("missing", "user", "scope", "new-content");
            memory.deleteUserMemory("user", "scope");
            memory.deleteScopeMemory("scope");
            assertNull(memory.getScopeConfig("scope"));
            memory.setScopeConfig("scope", Map.of(
                    "user_profile_definition", "test-profile",
                    "model_client_cfg", Map.of("client_id", "scope-model", "client_provider", "openai",
                            "api_base", "http://127.0.0.1:1/v1", "api_key", "scope-secret")));
            Map<String, Object> config = memory.getScopeConfig("scope");
            assertEquals("test-profile", config.get("user_profile_definition"));
            assertFalse(config.toString().contains("scope-secret"));
            assertFalse(((Map<?, ?>) config.get("model_client_cfg")).containsKey("api_key"));
            memory.deleteScopeConfig("scope");
            assertNull(memory.getScopeConfig("scope"));
        }
        assertTrue(memory.isClosed());
        memory.close();
        assertThrows(IllegalStateException.class, () -> memory.getVariables("user", "scope", null));
    }

    @Test
    void sqlite_messages_survive_reopening(@TempDir Path directory) {
        String path = directory.resolve("memory.sqlite").toString();
        try (LongTermMemory memory = nativeBuilder().sqlitePath(path).build()) {
            addMessage(memory, new ScopeKey("user", "scope", "session"), "persisted",
                    Instant.parse("2026-10-31T00:00:00Z"));
        }
        try (LongTermMemory memory = nativeBuilder().sqlitePath(path).build()) {
            List<Map<String, Object>> messages = memory.recentMessages("user", "scope", "session", 10);
            assertEquals(1, messages.size());
            assertEquals("persisted", messages.get(0).get("content"));
        }
    }

    private static LongTermMemory.Builder nativeBuilder() {
        ModelClientConfig client = ModelClientConfig.builder()
                .clientProvider("openai").apiBase("http://127.0.0.1:1/v1")
                .apiKey("test-secret").build();
        ModelRequestConfig request = ModelRequestConfig.builder().modelName("test-model").build();
        return LongTermMemory.builder().model(client, request);
    }

    /** 一份 (user, scope, session) 定位三件套，避免辅助方法参数过多。 */
    private record ScopeKey(String user, String scope, String session) {
    }

    private static void addMessage(LongTermMemory memory, ScopeKey key, String content, Instant timestamp) {
        Map<String, Object> result = memory.addMessages(new LongTermMemory.AddMessagesSpec(
                List.of(Map.of("role", "user", "content", content)), null,
                key.user(), key.scope(), key.session(), timestamp, false, 0));
        assertTrue(((List<?>) result.get("variables")).isEmpty());
    }

    /** 构造不关联原生资源的测试对象，只验证 Java 在跨 JNI 边界之前的错误处理。 */
    private static LongTermMemory unbackedMemory() throws Exception {
        var constructor = LongTermMemory.class.getDeclaredConstructor(String.class);
        constructor.setAccessible(true);
        return constructor.newInstance("java-validation-only");
    }

    private static void assertRedacted(org.junit.jupiter.api.function.Executable action) {
        IllegalArgumentException error = assertThrows(IllegalArgumentException.class, action);
        assertFalse(error.getMessage().contains("test-secret"));
    }
}
