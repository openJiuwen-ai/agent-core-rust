package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.memory.LongTermMemory;
import com.openjiuwen.core.singleagent.rail.ReActAgentMemoryRail;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** Java 参数错误必须在加载 JNI、创建数据库或发送请求之前报告。 */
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

    private static void assertRedacted(org.junit.jupiter.api.function.Executable action) {
        IllegalArgumentException error = assertThrows(IllegalArgumentException.class, action);
        assertFalse(error.getMessage().contains("test-secret"));
    }
}
