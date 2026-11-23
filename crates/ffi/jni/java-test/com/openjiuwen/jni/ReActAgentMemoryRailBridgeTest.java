/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.ReActAgentMemoryRail;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Test;

import javax.tools.ToolProvider;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 跨 .so Arc 桥端到端回归（桌面 JVM 双 native 库）。
 *
 * <p>memory AAR（libjiuwen_memory_jni）与 core AAR（libjiuwenrust_jni）在同一
 * JVM 内各自独立加载，本测试走完反射桥全链路：{@code new
 * ReActAgentMemoryRail(memory, scope, config)} 构造（duck-typing 探测
 * nativeEngineInfo）→ registerRail → engineInfo 快照 → 构建指纹校验 → 借用
 * 指针装配 → Rust rail 以带边界标记的 system 消息注入 → waitForRails →
 * unregisterRail detach → close 释放。引擎创建期把模型客户端与 HTTP
 * embedding 钉扎到归属运行时（双 tokio 修正 A2），召回注入与异步抽取写
 * 都必须在该钉扎下工作——本测试因此同时覆盖 RuntimePinnedModelClient 与
 * RuntimePinnedEmbedding 的跨 .so 真实链路。</p>
 *
 * <p>memory AAR 的 Java 门面在独立 classloader 中按源码现场编译：core 测试
 * 类路径刻意不含 {@code com.openjiuwen.memory.*}——保持两 AAR Java 面互不
 * 编译依赖正是反射桥的前提。若 jiuwen_memory_jni 库不在 java.library.path
 * （如只构建了 core 侧），测试跳过而非失败。</p>
 */
class ReActAgentMemoryRailBridgeTest {

    @Test
    void bridgeRailAttachesInjectsAndDetachesAcrossTwoNativeLibraries() throws Exception {
        // 先经门面自己的 classloader 触发 jiuwen_memory_jni 加载：JNI_OnLoad 的
        // FindClass 按发起加载的 loader 解析 com/openjiuwen/memory/*。库缺失
        // （只构建了 core 侧）时跳过而非失败。
        Class<?> facade;
        try {
            facade = loadMemoryFacade();
        } catch (UnsatisfiedLinkError missingNative) {
            Assumptions.assumeTrue(false, "跨 .so 桥测试需要 target 目录同时存在"
                    + " libjiuwen_memory_jni（先 cargo build -p openjiuwen-memory-jni）: "
                    + missingNative.getMessage());
            return;
        }
        List<String> requestBodies = new ArrayList<>();
        HttpServer server = startBridgeMockModel(requestBodies);
        ReActAgent agent = null;
        Object memory = null;
        try {
            int port = server.getAddress().getPort();

            // ── 1) 独立 classloader 装载 memory AAR 门面并构建 in_memory 引擎 ──
            //    embedding(...) 打开 vector_enabled：无它 rail 的 effective_config
            //    会关闭全部记忆开关（注入静默消失）；HTTP embedding 同时让
            //    RuntimePinnedEmbedding 的钉扎（调用回归属运行时）进入覆盖。
            Object builder = facade.getMethod("builder").invoke(null);
            Class<?> builderClass = builder.getClass();
            builder = builderClass.getMethod("model", String.class, String.class).invoke(builder,
                    "{\"client_id\":\"bridge-memory-ci\",\"client_provider\":\"openai\","
                            + "\"api_key\":\"ci-key\",\"api_base\":\"http://127.0.0.1:" + port + "\"}",
                    "{\"model_name\":\"mock-model\"}");
            builder = builderClass
                    .getMethod("embedding", String.class, String.class, String.class, int.class)
                    .invoke(builder, "mock-embedding", "http://127.0.0.1:" + port, null, 8);
            builder = builderClass.getMethod("inMemory").invoke(builder);
            memory = builderClass.getMethod("build").invoke(builder);

            // ── 2) core AAR 侧：常规 ReActAgent（模型指向同一 mock 端点） ──
            ReActAgentConfig rc = new ReActAgentConfig();
            rc.configureModelClient("OpenAI", "ci-test-key",
                    "http://127.0.0.1:" + port, "mock-model", false);
            AgentCard card = new AgentCard();
            card.setName("rail_bridge_memory_ci");
            card.setDescription("cross-.so memory rail bridge regression");
            agent = new ReActAgent(card);
            agent.configure(rc);

            // ── 3) 正统挂载：一行构造 + registerRail（反射桥在此触发） ──
            ReActAgentMemoryRail rail = new ReActAgentMemoryRail(memory, "bridge-scope",
                    Map.of("enable_long_term_mem", true));
            agent.registerRail(rail);

            // ── 4) invoke：payload 带 user_id，Rust rail 必须以带边界标记的
            //       system 消息注入（非拼 query），并携带 rail 瞬态元数据 ──
            Map<String, Object> input = new LinkedHashMap<>();
            input.put("query", "say hi");
            input.put("conversation_id", "bridge-conv-1");
            input.put("user_id", "bridge-user");
            agent.invoke(input, null);
            agent.waitForRails();

            assertTrue(requestBodies.stream().anyMatch(body -> body.contains("<long_term_memory>")),
                    "记忆 rail 必须以带边界标记的 system 消息注入；requests=" + requestBodies);
            assertTrue(requestBodies.stream().anyMatch(body -> body.contains("sys_long_term_memory")),
                    "注入必须携带记忆 rail 的召回字段（openjiuwen_react_memory 元数据"
                            + "是 ctx.inputs 层的 rail 瞬态状态，不出现在 OpenAI wire 上，"
                            + "由 rail 单元测试断言）；requests=" + requestBodies);

            // ── 5) 写任务 drain 与 detach：waitForMemory 验证异步抽取写闭环
            //       （不抛 = 坑 2 已解）；借用释放路径不崩（destroy 前先 detach） ──
            rail.waitForMemory(instanceIdOf(agent));
            agent.unregisterRail(rail);
        } finally {
            if (agent != null) {
                agent.destroy();
            }
            if (memory != null) {
                memory.getClass().getMethod("close").invoke(memory);
            }
            server.stop(0);
        }
    }

    @Test
    void bridgeRailRejectsObjectsWithoutEngineInfo() {
        assertThrows(IllegalArgumentException.class,
                () -> new ReActAgentMemoryRail(new Object(), "scope", Map.of()));
        assertThrows(IllegalArgumentException.class,
                () -> new ReActAgentMemoryRail("not-a-memory", "scope"));
    }

    /**
     * 临时复现探针（demo 真机回归暴露的缺口）：与 BBP demo 完全同构的 rail 配置——
     * enable_long_term_mem=false + mem_variables 七件套——经桥装配后，第一轮写入变量、
     * 第二轮召回必须以 sys_memory_variables 注入。若失败即桥装配丢失 mem_variables。
     */
    @Test
    void bridgeRailInjectsRecalledVariablesWithDemoShapedConfig() throws Exception {
        Class<?> facade;
        try {
            facade = loadMemoryFacade();
        } catch (UnsatisfiedLinkError missingNative) {
            Assumptions.assumeTrue(false, "跨 .so 桥测试需要 target 目录同时存在"
                    + " libjiuwen_memory_jni（先 cargo build -p openjiuwen-memory-jni） "
                    + missingNative.getMessage());
            return;
        }
        List<String> requestBodies = new ArrayList<>();
        HttpServer server = startVariableAwareMockModel(requestBodies);
        ReActAgent agent = null;
        Object memory = null;
        try {
            int port = server.getAddress().getPort();

            Object builder = facade.getMethod("builder").invoke(null);
            Class<?> builderClass = builder.getClass();
            builder = builderClass.getMethod("model", String.class, String.class).invoke(builder,
                    "{\"client_id\":\"bridge-vars-ci\",\"client_provider\":\"openai\","
                            + "\"api_key\":\"ci-key\",\"api_base\":\"http://127.0.0.1:" + port + "\"}",
                    "{\"model_name\":\"mock-model\"}");
            builder = builderClass
                    .getMethod("embedding", String.class, String.class, String.class, int.class)
                    .invoke(builder, "mock-embedding", "http://127.0.0.1:" + port, null, 8);
            builder = builderClass.getMethod("inMemory").invoke(builder);
            memory = builderClass.getMethod("build").invoke(builder);

            ReActAgentConfig rc = new ReActAgentConfig();
            rc.configureModelClient("OpenAI", "ci-test-key",
                    "http://127.0.0.1:" + port, "mock-model", false);
            AgentCard card = new AgentCard();
            card.setName("rail_bridge_vars_ci");
            card.setDescription("cross-.so memory rail variables regression");
            agent = new ReActAgent(card);
            agent.configure(rc);

            Map<String, Object> config = new LinkedHashMap<>();
            config.put("enable_long_term_mem", false);
            config.put("enable_user_profile", false);
            config.put("enable_semantic_memory", false);
            config.put("enable_episodic_memory", false);
            config.put("enable_summary_memory", false);
            config.put("mem_variables", List.of(
                    param("姓名", "用户自报的姓名"),
                    param("饮品", "用户喜欢喝的饮品"),
                    param("居住地", "用户家所在的地址或地点")));
            ReActAgentMemoryRail rail = new ReActAgentMemoryRail(memory, "bridge-scope", config);
            agent.registerRail(rail);

            Map<String, Object> input = new LinkedHashMap<>();
            input.put("query", "请记住，我家在唯一的测试地点 ReActHome-bridge-vars。");
            input.put("conversation_id", "bridge-conv-1");
            input.put("user_id", "bridge-user");
            agent.invoke(input, null);
            agent.waitForRails();

            requestBodies.clear();
            Map<String, Object> recall = new LinkedHashMap<>();
            recall.put("query", "我家在哪？");
            recall.put("conversation_id", "bridge-conv-2");
            recall.put("user_id", "bridge-user");
            agent.invoke(recall, null);

            assertTrue(requestBodies.stream().anyMatch(body -> body.contains("sys_memory_variables")),
                    "变量召回必须以 sys_memory_variables 注入；requests=" + requestBodies);
            assertTrue(requestBodies.stream().anyMatch(body -> body.contains("ReActHome-bridge-vars")),
                    "注入必须携带已写入的居住地；requests=" + requestBodies);
            agent.waitForRails();
            agent.unregisterRail(rail);
        } finally {
            if (agent != null) {
                agent.destroy();
            }
            if (memory != null) {
                memory.getClass().getMethod("close").invoke(memory);
            }
            server.stop(0);
        }
    }

    /** 与 demo DemoAgentSpec.memoryVariables 同构的变量定义（snake_case 键，GSON 序列化形态）。 */
    private static Map<String, Object> param(String name, String description) {
        Map<String, Object> p = new LinkedHashMap<>();
        p.put("name", name);
        p.put("description", description);
        p.put("param_type", "string");
        p.put("required", false);
        return p;
    }

    /**
     * 感短：分析感短返回一个居住地变量（写闭环）；召回轮原样回 "done"。
     */
    private static HttpServer startVariableAwareMockModel(List<String> requestBodies) throws Exception {
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/chat/completions", exchange -> {
            String requestBody = new String(exchange.getRequestBody().readAllBytes(),
                    StandardCharsets.UTF_8);
            synchronized (requestBodies) {
                requestBodies.add(requestBody);
            }
            String content;
            if (requestBody.contains("has_key_information")) {
                content = requestBody.contains("ReActHome-bridge-vars")
                        ? "{\"has_key_information\": true, \"variables\": ["
                                + "{\"variable_key\": \"居住地\", \"variable_value\": \"ReActHome-bridge-vars\"}], "
                                + "\"summary\": \"用户家在ReActHome-bridge-vars。\"}"
                        : "{\"has_key_information\": false, \"variables\": [], \"summary\": \"\"}";
            } else {
                content = "done";
            }
            respondJson(exchange, chatCompletion(content));
        });
        server.createContext("/embeddings", exchange -> respondJson(exchange,
                "{\"embeddings\": [[0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8]]}"));
        server.start();
        return server;
    }

    // ── fake OpenAI endpoint（记忆抽取感知） ─────────────────────────────────

    /**
     * 三应答 mock：
     * <ul>
     * <li>{@code /embeddings} — 恒定 8 维向量（与 Builder.embedding 的 dimension 一致）；</li>
     * <li>{@code /chat/completions} 请求含 {@code has_key_information}（记忆分析
     * prompt 的渲染特征）— 返回合法分析 JSON：has_key_information=false 即
     * 抽取闭环一次成功（非法输出会走 3 次重试后落空结果）；</li>
     * <li>其余（ReAct 对话循环）— 纯文本 "done"。</li>
     * </ul>
     */
    private static HttpServer startBridgeMockModel(List<String> requestBodies) throws Exception {
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/chat/completions", exchange -> {
            String requestBody = new String(exchange.getRequestBody().readAllBytes(),
                    StandardCharsets.UTF_8);
            synchronized (requestBodies) {
                requestBodies.add(requestBody);
            }
            String content = requestBody.contains("has_key_information")
                    ? "{\"has_key_information\": false, \"variables\": [], \"summary\": \"\"}"
                    : "done";
            respondJson(exchange, chatCompletion(content));
        });
        server.createContext("/embeddings", exchange -> respondJson(exchange,
                "{\"embeddings\": [[0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8]]}"));
        server.start();
        return server;
    }

    /** OpenAI chat completion 信封，content 按需转义。 */
    private static String chatCompletion(String content) {
        String escaped = content.replace("\\", "\\\\").replace("\"", "\\\"");
        return "{\"id\":\"chatcmpl-test\",\"object\":\"chat.completion\",\"created\":0,"
                + "\"model\":\"mock-model\",\"choices\":[{\"index\":0,\"message\":"
                + "{\"role\":\"assistant\",\"content\":\"" + escaped + "\"},"
                + "\"finish_reason\":\"stop\"}],"
                + "\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":1,\"total_tokens\":2}}";
    }

    private static void respondJson(HttpExchange exchange, String body) throws java.io.IOException {
        byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
        exchange.getResponseHeaders().add("Content-Type", "application/json");
        exchange.sendResponseHeaders(200, bytes.length);
        try (OutputStream os = exchange.getResponseBody()) {
            os.write(bytes);
        }
    }

    /** jiuwen_memory_jni 库已加载与否的缓存（一个 JVM 内只允许一个 classloader 加载它）。 */
    private static Class<?> cachedFacade;

    /**
     * 现场编译 memory AAR 的 Java 门面并装入独立 classloader。native 库由门面
     * 类自己的静态块触发加载（JNI_OnLoad 期间 FindClass 依赖发起 loader），
     * 因此本方法整个 JVM 生命周期内只执行一次并缓存结果。
     */
    private static Class<?> loadMemoryFacade() throws Exception {
        if (cachedFacade != null) {
            return cachedFacade;
        }
        Path memoryJava = Path.of(System.getProperty("user.dir"))
                .resolve("..").resolve("jni-memory").resolve("java").normalize();
        if (!Files.isDirectory(memoryJava)) {
            throw new IllegalStateException("memory AAR java sources not found at " + memoryJava);
        }
        List<Path> sources;
        try (Stream<Path> walk = Files.walk(memoryJava)) {
            sources = walk.filter(path -> path.toString().endsWith(".java")).toList();
        }
        Path classes = Files.createTempDirectory("memory-aar-classes");
        String classpath = System.getProperty("surefire.test.class.path",
                System.getProperty("java.class.path"));
        var compiler = ToolProvider.getSystemJavaCompiler();
        List<String> javacArgs = new ArrayList<>(List.of("-encoding", "UTF-8",
                "-classpath", classpath, "-d", classes.toString()));
        sources.forEach(path -> javacArgs.add(path.toString()));
        assertEquals(0, compiler.run(null, null, null, javacArgs.toArray(new String[0])),
                "memory AAR Java 门面必须可编译");
        URLClassLoader loader = new URLClassLoader(new URL[] {classes.toUri().toURL()},
                ReActAgentMemoryRailBridgeTest.class.getClassLoader());
        // 先触发 JniLongTermMemory 的静态块（loadLibrary），再暴露门面类。
        Class.forName("com.openjiuwen.memory.JniLongTermMemory", true, loader);
        cachedFacade = Class.forName("com.openjiuwen.memory.LongTermMemory", true, loader);
        return cachedFacade;
    }

    /** 从 ReActAgent 取原生实例 ID（waitForMemory 按实例标识等待）。 */
    private static String instanceIdOf(ReActAgent agent) throws Exception {
        var field = ReActAgent.class.getDeclaredField("jniAgent");
        field.setAccessible(true);
        Object jniAgent = field.get(agent);
        return (String) jniAgent.getClass().getMethod("getInstanceId").invoke(jniAgent);
    }
}
