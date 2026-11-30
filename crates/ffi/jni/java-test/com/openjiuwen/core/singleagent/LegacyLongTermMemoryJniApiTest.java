package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.common.logging.Loggers;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import javax.tools.ToolProvider;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 验证新增原生操作入口后，旧版 Java 类的三个原生方法仍能完整注册。 */
class LegacyLongTermMemoryJniApiTest {
    @Test
    void legacy_class_without_operate_keeps_create_search_and_destroy(@TempDir Path directory)
            throws Exception {
        Path[] sources = writeProbeSources(directory);

        String classpath = System.getProperty("surefire.test.class.path", System.getProperty("java.class.path"));
        var compiler = ToolProvider.getSystemJavaCompiler();
        assertNotNull(compiler, "JNI compatibility tests require a JDK");
        int compiled = compiler.run(null, null, null, "-encoding", "UTF-8", "-classpath", classpath,
                "-d", directory.toString(), sources[0].toString(), sources[1].toString());
        assertEquals(0, compiled, "Legacy Java API probe must compile");

        String executable = System.getProperty("os.name").startsWith("Windows") ? "java.exe" : "java";
        String childClasspath = directory + java.io.File.pathSeparator + classpath;
        Path output = directory.resolve("legacy-memory-probe.log");
        Process child = new ProcessBuilder(Path.of(System.getProperty("java.home"), "bin", executable).toString(),
                "-Djava.library.path=" + System.getProperty("java.library.path"),
                "-classpath", childClasspath, "LegacyMemoryProbe")
                .redirectErrorStream(true)
                .start();
        // G.FIO.04：调用 waitFor()/exitValue() 之前必须把子进程的 stdout/stderr 读空，
        // 否则子进程输出量超过管道缓冲时会阻塞，测试随之超时。读取线程同时把合并后的
        // 输出落盘，供后面的断言使用。日志文件由本线程打开，读取线程只写不关。
        try (OutputStream logOut = Files.newOutputStream(output)) {
            Thread drain = startOutputDrain(child, logOut);
            try {
                assertTrue(child.waitFor(60, TimeUnit.SECONDS), "Legacy Java API probe timed out");
                drain.join(TimeUnit.SECONDS.toMillis(10));
            } finally {
                if (child.isAlive()) child.destroyForcibly();
            }
        }
        String log = Files.readString(output, StandardCharsets.UTF_8);
        assertEquals(0, child.exitValue(), log);
        assertTrue(log.contains("legacy-memory-api-ok"), log);
    }

    /**
     * 后台把子进程合并后的输出持续读空并写入日志文件，返回读取线程。
     *
     * <p>日志文件由**测试线程**打开后交给读取线程使用：读取线程只负责把数据往里灌，
     * 线程结束时无需关闭输出流。这样 {@code join()} 返回后数据一定已经落盘，
     * 不存在「子进程已退出、读取线程已返回、但流尚未关闭导致数据还在缓冲里」的竞态。
     */
    private static Thread startOutputDrain(Process child, OutputStream logOut) {
        Thread drain = Executors.defaultThreadFactory().newThread(() -> {
            try (InputStream childOut = child.getInputStream()) {
                childOut.transferTo(logOut);
            } catch (IOException e) {
                Loggers.AGENT.error("Failed to drain legacy memory probe output: " + e.getMessage());
            }
        });
        drain.setDaemon(true);
        drain.setUncaughtExceptionHandler((thread, error) ->
                Loggers.AGENT.error("Legacy memory probe drain failed: " + error.getMessage()));
        drain.start();
        return drain;
    }

    /** 在临时目录写出"旧版 JniLongTermMemory + 探针 main"两个源文件。 */
    private static Path[] writeProbeSources(Path directory) throws Exception {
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
            return new Path[] {source, probe};
    }

}
