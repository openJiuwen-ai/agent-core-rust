package com.openjiuwen.core.singleagent;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import javax.tools.ToolProvider;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 验证新增原生操作入口后，旧版 Java 类的三个原生方法仍能完整注册。 */
class LegacyLongTermMemoryJniApiTest {
    @Test
    void legacy_class_without_operate_keeps_create_search_and_destroy(@TempDir Path directory)
            throws Exception {
        Path source = directory.resolve("com/openjiuwen/jni/JniLongTermMemory.java");
        Files.createDirectories(source.getParent());
        // 在独立 JVM 中加载扩展前的类定义，避免当前测试进程已加载新版类而掩盖兼容性问题。
        Files.writeString(source, """
                package com.openjiuwen.jni;
                public final class JniLongTermMemory {
                    static { NativeLibLoader.load(); }
                    public static native String create(String client, String request, String memory);
                    public static native String search(String id, String query, String user, String scope, int limit);
                    public static native String destroy(String id);
                }
                """, StandardCharsets.UTF_8);
        Path probe = directory.resolve("LegacyMemoryProbe.java");
        Files.writeString(probe, """
                import com.google.gson.JsonObject;
                import com.google.gson.JsonParser;
                import com.openjiuwen.jni.JniLongTermMemory;
                public final class LegacyMemoryProbe {
                    public static void main(String[] arguments) {
                        JsonObject client = new JsonObject();
                        client.addProperty("client_id", "legacy-memory-test");
                        client.addProperty("client_provider", "openai");
                        client.addProperty("api_key", "test-key");
                        client.addProperty("api_base", "http://127.0.0.1:1/v1");
                        JsonObject request = new JsonObject();
                        request.addProperty("model_name", "test-model");
                        JsonObject config = new JsonObject();
                        config.addProperty("sqlite_path", ":memory:");
                        JsonObject created = JsonParser.parseString(JniLongTermMemory.create(
                                client.toString(), request.toString(), config.toString())).getAsJsonObject();
                        if (!created.has("memory_id")) throw new AssertionError(created);
                        String id = created.get("memory_id").getAsString();
                        JsonObject searched = JsonParser.parseString(JniLongTermMemory.search(id, "hello", "user", "scope", 10)).getAsJsonObject();
                        if (!searched.has("memories") || !searched.get("memories").isJsonArray()
                                || !searched.has("variables") || !searched.get("variables").isJsonObject()
                                || !searched.has("total") || searched.get("total").getAsInt() != 0)
                            throw new AssertionError(searched);
                        JsonObject destroyed = JsonParser.parseString(JniLongTermMemory.destroy(id)).getAsJsonObject();
                        if (!destroyed.get("removed").getAsBoolean()) throw new AssertionError(destroyed);
                        System.out.println("legacy-memory-api-ok");
                    }
                }
                """, StandardCharsets.UTF_8);
        String classpath = System.getProperty("surefire.test.class.path", System.getProperty("java.class.path"));
        var compiler = ToolProvider.getSystemJavaCompiler();
        assertNotNull(compiler, "JNI compatibility tests require a JDK");
        int compiled = compiler.run(null, null, null, "-encoding", "UTF-8", "-classpath", classpath,
                "-d", directory.toString(), source.toString(), probe.toString());
        assertEquals(0, compiled, "Legacy Java API probe must compile");

        String executable = System.getProperty("os.name").startsWith("Windows") ? "java.exe" : "java";
        String childClasspath = directory + java.io.File.pathSeparator + classpath;
        Path output = directory.resolve("legacy-memory-probe.log");
        Process child = new ProcessBuilder(Path.of(System.getProperty("java.home"), "bin", executable).toString(),
                "-Djava.library.path=" + System.getProperty("java.library.path"),
                "-classpath", childClasspath, "LegacyMemoryProbe")
                .redirectErrorStream(true).redirectOutput(output.toFile()).start();
        try {
            assertTrue(child.waitFor(60, TimeUnit.SECONDS), "Legacy Java API probe timed out");
            String log = Files.readString(output, StandardCharsets.UTF_8);
            assertEquals(0, child.exitValue(), log);
            assertTrue(log.contains("legacy-memory-api-ok"), log);
        } finally {
            if (child.isAlive()) child.destroyForcibly();
        }
    }
}
