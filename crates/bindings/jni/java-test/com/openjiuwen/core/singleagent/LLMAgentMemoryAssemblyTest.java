package com.openjiuwen.core.singleagent;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;

/** 装配选项编码无需加载 JNI；设备测试继续验证两条 Rust 入口的实际行为。 */
class LLMAgentMemoryAssemblyTest {
    @Test
    void both_modes_preserve_memory_and_embedding_configuration() {
        String source = "{\"sqlite_path\":\"/data/memory.sqlite\",\"embedding\":{"
                + "\"model_name\":\"embedding-test\",\"api_key\":\"test-secret\",\"dimension\":16}}";
        for (LLMAgent.MemoryAssembly mode : LLMAgent.MemoryAssembly.values()) {
            JsonObject config = JsonParser.parseString(
                    LLMAgent.withMemoryAssembly(source, mode)).getAsJsonObject();
            assertEquals(mode == LLMAgent.MemoryAssembly.DIRECT ? "direct" : "rail",
                    config.get("assembly_mode").getAsString());
            assertEquals("/data/memory.sqlite", config.get("sqlite_path").getAsString());
            assertEquals("test-secret", config.getAsJsonObject("embedding").get("api_key").getAsString());
            assertEquals(16, config.getAsJsonObject("embedding").get("dimension").getAsInt());
        }
    }

    @Test
    void explicit_mode_overrides_json_without_enabling_embedding() {
        JsonObject config = JsonParser.parseString(LLMAgent.withMemoryAssembly(
                "{\"sqlite_path\":\"memory.sqlite\",\"assembly_mode\":\"rail\"}",
                LLMAgent.MemoryAssembly.DIRECT)).getAsJsonObject();
        assertEquals("direct", config.get("assembly_mode").getAsString());
        assertFalse(config.has("embedding"));
    }

    @Test
    void malformed_configuration_errors_do_not_expose_credentials() {
        for (String source : new String[] {null, "null", "[]", "7", "{\"api_key\":\"test-secret\", "}) {
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class,
                    () -> LLMAgent.withMemoryAssembly(source, LLMAgent.MemoryAssembly.RAIL));
            assertFalse(error.getMessage().contains("test-secret"));
        }
        assertThrows(IllegalArgumentException.class,
                () -> LLMAgent.withMemoryAssembly("{}", null));
    }
}
