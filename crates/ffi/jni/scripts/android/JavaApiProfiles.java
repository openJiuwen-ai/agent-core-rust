import java.io.IOException;
import java.io.DataInputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.ArrayDeque;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.jar.JarFile;
import java.util.regex.Pattern;
import javax.tools.ToolProvider;
import java.util.logging.Level;
import java.util.logging.Logger;
/** Android Java 档位源码筛选和产物校验工具，仅依赖构建已有的 JDK 21。 */
class JavaApiProfiles {
    /**
     * 构建期工具的日志器：用 JDK 自带的 java.util.logging。
     * <p>本文件由脚本以 {@code java JavaApiProfiles.java} 单文件源码方式启动，
     * 编译期没有任何外部 classpath，因此不能依赖 slf4j 等第三方日志门面。
     */
    private static final Logger LOG = Logger.getLogger(JavaApiProfiles.class.getName());

    private static final Pattern BEGIN = Pattern.compile(
            "// ANDROID_PROFILE_BEGIN:(cockipt_device|l1|l2|workflow|a2a_remote|controller_agent|session|mcp)");
    private static final Pattern IMPORT = Pattern.compile("import (com\\.openjiuwen\\.[\\w.]+);");
    private static final Pattern CLASS_REFERENCE = Pattern.compile("com/openjiuwen/[\\w$/]+");

    /**
     * prepare 生成独立源码；verify 核验 classes.jar；stamp/check-native 防止复用其他档位的 so。
     * @param args 操作、JNI crate 路径、档位，以及 verify/stamp/check-native 的产物路径
     * @throws Exception 配置、源码或产物不匹配时立即中止构建
     */
    public static void main(String[] args) throws Exception {
        if (args.length < 3) {
            throw new IllegalArgumentException("Usage: JavaApiProfiles.java <prepare|verify|stamp|check-native> <crate> <profile> [artifact] [cargoProfile,logFeature]");
        }
        Path crate = Path.of(args[1]).toAbsolutePath().normalize();
        String profile = args[2];
        int level = level(profile);
        if ("stamp".equals(args[0]) || "check-native".equals(args[0])) {
            nativeStamp(args[0], Path.of(args[3]), profile + "," + args[4]);
            return;
        }
        Map<String, Integer> tiers = readTiers(crate);
        Profile active = activeProfile(profile, level, tiers, crate);
        Path output = crate.resolve("target/android/" + profile);
        switch (args[0]) {
            case "prepare" -> prepare(crate, output, tiers, active);
            case "verify" -> verify(output, tiers, active, Path.of(args[3]));
            default -> throw new IllegalArgumentException("Unknown operation: " + args[0]);
        }
    }

    private static Profile activeProfile(
            String name, int level, Map<String, Integer> tiers, Path crate) throws IOException {
        // 设备档是非线性档位：成员由 allowlist 精确给出，不能按 L0⊂…⊂L2 阶梯展开。
        if (!isAllowlistProfile(name)) {
            Set<String> included = new TreeSet<>();
            tiers.forEach((path, required) -> {
                if (required <= level) included.add(path);
            });
            return new Profile(name, level, included);
        }
        Set<String> included = new TreeSet<>();
        Path allowlist = crate.resolve("scripts/android/" + allowlistFile(name));
        for (String line : Files.readAllLines(allowlist)) {
            String path = line.strip();
            if (path.isEmpty() || path.startsWith("#")) continue;
            if (!path.startsWith("com/openjiuwen/") || !path.endsWith(".java")
                    || path.contains("..")) {
                throw new IllegalArgumentException("Invalid " + name + " entry: " + line);
            }
            if (!tiers.containsKey(path)) {
                throw new IllegalArgumentException(
                        name + " entry not in java-api-tiers.tsv: " + path);
            }
            if (!included.add(path)) {
                throw new IllegalArgumentException("Duplicate " + name + " entry: " + path);
            }
        }
        return new Profile(name, level, included);
    }

    /** Allowlist-based (non-linear) JNI profile and its Java member list. */
    private static boolean isAllowlistProfile(String name) {
        return "cockipt_device".equals(name);
    }

    private static String allowlistFile(String name) {
        return switch (name) {
            case "cockipt_device" -> "java-api-cockipt-device.tsv";
            default -> throw new IllegalArgumentException("Unknown allowlist profile: " + name);
        };
    }

    private static int level(String profile) {
        return switch (profile) {
            case "l0" -> 0;
            // cockipt_device 在 java-api-tiers.tsv 中仍作「设备面」最低档标记（序号 1）；
            // 其完整成员集合改由 allowlist 给出。
            case "cockipt_device" -> 1;
            case "l1" -> 2;
            case "l2", "full" -> 3;
            // 正交能力标记：workflow/a2a_remote/controller_agent 仅 L2/Full；
            // mcp 从标准 L1 起；设备档 cockipt_device 不含 MCP。
            case "workflow", "a2a_remote", "controller_agent", "session" -> 3;
            case "mcp" -> 2;
            default -> throw new IllegalArgumentException("Unknown core profile: " + profile);
        };
    }

    /** 一个档位的成员集合：标准档位按 tier 阶梯展开，设备档用 allowlist。 */
    private record Profile(String name, int level, Set<String> included) {
        boolean includes(String path) {
            return included.contains(path);
        }

        boolean isDevice() {
            return isAllowlistProfile(name);
        }

        boolean supportsL2() {
            return level >= 3 && !isDevice();
        }

        /**
         * 源码内 `ANDROID_PROFILE_BEGIN:<region>` 的裁剪判断。
         * cockipt_device 是设备面，没有 MCP，也不含标准 L1、A2A、workflow 与
         * controller_agent；只保留设备面自身的区域和 L2 的 duplex/multi-agent 区域。
         */
        boolean regionAllowed(String region) {
            if (isDevice()) {
                // 设备面的 host embedding 等仍保留；MCP 区域与标准 L1 排除。
                return "cockipt_device".equals(region) || "l2".equals(region);
            }
            return JavaApiProfiles.level(region) <= level;
        }
    }

    private static Map<String, Integer> readTiers(Path crate) throws IOException {
        Map<String, Integer> tiers = new TreeMap<>();
        for (String line : Files.readAllLines(crate.resolve("scripts/android/java-api-tiers.tsv"))) {
            if (line.isBlank() || line.startsWith("#")) continue;
            String[] parts = line.split("\\t", -1);
            if (parts.length != 2 || !isApiPath(parts[1])) {
                throw new IllegalArgumentException("Invalid or duplicate Java API entry: " + line);
            }
            if (tiers.put(parts[1], level(parts[0])) != null) {
                throw new IllegalArgumentException("Invalid or duplicate Java API entry: " + line);
            }
        }
        // 每个文件必须显式归档。新增文件或过期条目都会报错，避免新 API 意外漏入低档位。
        TreeSet<String> actual = new TreeSet<>();
        try (var paths = Files.walk(crate.resolve("java"))) {
            paths.filter(p -> p.toString().endsWith(".java"))
                    .forEach(p -> actual.add(crate.resolve("java").relativize(p).toString().replace('\\', '/')));
        }
        if (!actual.equals(tiers.keySet())) {
            TreeSet<String> missing = new TreeSet<>(actual);
            missing.removeAll(tiers.keySet());
            TreeSet<String> stale = new TreeSet<>(tiers.keySet());
            stale.removeAll(actual);
            throw new IllegalStateException("Update java-api-tiers.tsv: unclassified=" + missing + ", stale=" + stale);
        }
        return tiers;
    }

    /**
     * 判断档位表第二列是否为合法的 Java API 相对路径。
     *
     * @param path 档位表中的路径单元格
     * @return 位于 {@code com/openjiuwen/} 下、以 {@code .java} 结尾且不含 {@code ..} 时返回 {@code true}
     */
    private static boolean isApiPath(String path) {
        return path.startsWith("com/openjiuwen/")
                && path.endsWith(".java")
                && !path.contains("..");
    }

    private static void prepare(
            Path crate, Path output, Map<String, Integer> tiers, Profile profile) throws IOException {
        clearGenerated(output);
        for (var entry : tiers.entrySet()) {
            if (!profile.includes(entry.getKey())) continue;
            String source = filter(Files.readString(crate.resolve("java/" + entry.getKey())), tiers, profile);
            Path destination = output.resolve("sources/" + entry.getKey());
            Files.createDirectories(destination.getParent());
            Files.writeString(destination, source);
        }
        LOG.log(Level.INFO, "Java API sources: {0}", output.resolve("sources"));
    }

    /**
     * 清理固定档位目录中的生成源码和 class，避免旧档位、删掉的内部类或旧编译缓存被重新打包。
     *
     * @param output 档位输出目录
     * @throws IOException 目录遍历或删除失败时抛出
     */
    private static void clearGenerated(Path output) throws IOException {
        for (String name : List.of("sources", "classes", "maven-status", "generated-sources")) {
            Path generated = output.resolve(name);
            if (!Files.exists(generated)) continue;
            try (var paths = Files.walk(generated)) {
                for (Path path : paths.sorted(java.util.Comparator.reverseOrder()).toList()) Files.delete(path);
            }
        }
    }

    private static String filter(
            String source, Map<String, Integer> tiers, Profile profile) {
        StringBuilder selected = new StringBuilder();
        ArrayDeque<String> regions = new ArrayDeque<>();
        for (String line : source.lines().toList()) {
            if (keepLine(line, regions, tiers, profile)) {
                selected.append(line).append('\n');
            }
        }
        if (!regions.isEmpty()) throw new IllegalArgumentException("Unclosed ANDROID_PROFILE_BEGIN");
        return selected.toString();
    }

    /**
     * 处理源码中的一行：维护档位区域栈，并判断该行是否应写入筛选结果。
     *
     * @param line    原始行
     * @param regions 档位区域栈（进入区域时压栈，遇到 END 时出栈）
     * @param tiers   档位表
     * @param profile 当前档位
     * @return 该行属于当前档位时返回 {@code true}
     */
    private static boolean keepLine(
            String line, ArrayDeque<String> regions, Map<String, Integer> tiers, Profile profile) {
        String trimmed = line.strip();
        var begin = BEGIN.matcher(trimmed);
        boolean keep;
        if (begin.matches()) {
            regions.push(begin.group(1));
            keep = false;
        } else if ("// ANDROID_PROFILE_END".equals(trimmed)) {
            if (regions.isEmpty()) throw new IllegalArgumentException("Unmatched ANDROID_PROFILE_END");
            regions.pop();
            keep = false;
        } else if (trimmed.contains("ANDROID_PROFILE_BEGIN")) {
            throw new IllegalArgumentException("Invalid profile region: " + line);
        } else if (regions.stream().anyMatch(region -> !profile.regionAllowed(region))) {
            keep = false;
        } else {
            keep = !isExcludedImport(trimmed, tiers, profile);
        }
        return keep;
    }

    /**
     * 判断 import 行是否指向当前档位之外的类型。
     * <p>import 与显式类清单使用同一边界，禁止 javac 通过原始源码目录隐式补编高档位类型。
     *
     * @param trimmed 去掉首尾空白的行
     * @param tiers   档位表
     * @param profile 当前档位
     * @return 被裁掉类型的 import 行返回 {@code true}
     */
    private static boolean isExcludedImport(String trimmed, Map<String, Integer> tiers, Profile profile) {
        var imported = IMPORT.matcher(trimmed);
        if (!imported.matches()) {
            return false;
        }
        String path = imported.group(1).replace('.', '/') + ".java";
        Integer required = tiers.get(path);
        return required != null && !profile.includes(path);
    }

    private static void verify(
            Path output, Map<String, Integer> tiers, Profile profile, Path jar) throws IOException {
        TreeSet<String> found = new TreeSet<>();
        int classes = 0;
        try (JarFile archive = new JarFile(jar.toFile())) {
            for (var entry : archive.stream().toList()) {
                String name = entry.getName();
                if (!name.endsWith(".class")) continue;
                classes++;
                // 匿名类、record、Lombok builder 等内部类随所属源文件核验，不按宽泛的包名前缀删除。
                String owner = name.contains("$") ? name.substring(0, name.indexOf('$')) : name.substring(0, name.length() - 6);
                if (!tiers.containsKey(owner + ".java") || !profile.includes(owner + ".java")) {
                    throw new IllegalStateException("Unexpected class in AAR: " + name);
                }
                found.add(owner + ".java");
                try (InputStream bytes = archive.getInputStream(entry)) {
                    verifyReferences(bytes, name, tiers, profile);
                }
            }
        }
        if (!found.equals(profile.included())) {
            TreeSet<String> missing = new TreeSet<>(profile.included());
            missing.removeAll(found);
            throw new IllegalStateException("Missing AAR classes: " + missing);
        }
        // 从外部调用方视角验证：只用最终 classes.jar，既检查支持接口能编译，也检查越档调用必须失败。
        boolean device = profile.isDevice();
        boolean l2 = profile.supportsL2();
        boolean l1Plus = profile.level() >= 2 && !device;
        boolean memory = profile.level() >= 1 || device;
        Path probes = output.resolve("consumer-check");
        Files.createDirectories(probes);
        // MCP 只在标准 L1+ 提供；cockipt_device 使用 duplex_core，不含 MCP。
        boolean mcp = l1Plus;
        probeCoreApis(probes, jar, memory, l1Plus, l2, mcp);
        probeSystemApis(probes, jar);
        probe(probes, jar, "StreamingRemote", "com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent.streaming(\"a\", \"d\", null, true);", l2);
        probe(probes, jar, "Workflow", "com.openjiuwen.core.runner.Runner.runWorkflow(null, null, null, null);", l2);
        probe(probes, jar, "WorkflowResource", "com.openjiuwen.core.runner.Runner.resourceMgr().getWorkflow(\"w\");", l2);
        boolean deviceOrL2 = device || l2;
        probeWorkflowAndServerApis(probes, jar, l2, deviceOrL2);
        LOG.log(Level.INFO, "Java API verified: {0} classes; consumer compile checks passed", classes);
    }

    /** 核心面 probe：ReAct / 工具 / 记忆 / MCP / A2A / 模型客户端。 */
    private static void probeCoreApis(Path probes, Path jar, boolean memory, boolean l1Plus, boolean l2, boolean mcp) throws IOException {
        probe(probes, jar, "ReAct", "Object x = com.openjiuwen.core.singleagent.ReActAgent.class; com.openjiuwen.core.runner.Runner.release(\"s\");", true);
        probe(probes, jar, "LocalFunction", "Object x = com.openjiuwen.core.foundation.tool.function.LocalFunction.class;", true);
        probe(probes, jar, "Memory", "Object x = com.openjiuwen.core.memory.LongTermMemory.class;", memory);
        probe(probes, jar, "MemoryHostEmbedding", "com.openjiuwen.core.memory.LongTermMemory.builder().hostEmbedding(\"demo-embedding\"); Object x = com.openjiuwen.jni.JniEmbeddingProvider.class;", memory);
        probe(probes, jar, "MemoryEmbedding", "com.openjiuwen.core.memory.LongTermMemory.builder().embedding(\"m\", \"https://example.invalid/v1\", null, 128);", l1Plus);
        probe(probes, jar, "Mcp", "com.openjiuwen.core.runner.Runner.resourceMgr().addMcpServer(null, null, null);", mcp);
        probe(probes, jar, "McpBridge", "com.openjiuwen.jni.JniRunner.nativeRegisterMcpTools(0L, null, null);", mcp);
        probe(probes, jar, "A2aClient", "Object x = com.openjiuwen.jni.JniA2aClient.class;", l1Plus);
        probe(probes, jar, "A2aDiscovery", "Object x = com.openjiuwen.extensions.a2a.client.discovery.card.WellKnownAgentCardResolver.class;", l2);
        probe(probes, jar, "A2aCard", "Object x = com.openjiuwen.extensions.a2a.spec.A2aSpecConverter.class;", l1Plus);
        probe(probes, jar, "DashScope", "Object x = com.openjiuwen.core.foundation.llm.model_clients.DashScopeModelClient.class;", l1Plus);
        probe(probes, jar, "InferenceAffinity", "Object x = com.openjiuwen.core.foundation.llm.model_clients.InferenceAffinityModelClient.class;", l1Plus);
    }

    /** 系统操作面 probe：SysOperation 及其资源管理接口在所有档位都应可用。 */
    private static void probeSystemApis(Path probes, Path jar) throws IOException {
        // 系统操作在全部档位保留；从外部消费方验证共享上下文及资源管理接口没有被误裁剪。
        probe(probes, jar, "SysOperation", "Object x = com.openjiuwen.core.sysop.SysOperation.class;", true);
        probe(probes, jar, "SysOperationBridge", "Object x = com.openjiuwen.jni.JniSysOperation.class;", true);
        probe(probes, jar, "SysOperationAdd", "com.openjiuwen.core.runner.Runner.resourceMgr().addSysOperation(null, null);", true);
        probe(probes, jar, "SysOperationGet", "com.openjiuwen.core.runner.Runner.resourceMgr().getSysOperation(\"s\", null, null);", true);
        probe(probes, jar, "SysOperationCards", "com.openjiuwen.core.runner.Runner.resourceMgr().getSysOpToolCards(\"s\", null, null);", true);
        probe(probes, jar, "ContextSysOperation", "com.openjiuwen.core.context.ModelContext context = null; context.sysOperation();", true);
        probe(probes, jar, "HarnessCode", "Object x = com.openjiuwen.harness.tools.CodeTool.class;", true);
    }

    /** 编排面 probe：Workflow / Duplex / MultiAgent / Server。 */
    private static void probeWorkflowAndServerApis(Path probes, Path jar, boolean l2, boolean deviceOrL2) throws IOException {
        probe(probes, jar, "HostedSessions", "Object x = com.openjiuwen.core.duplexagent.DuplexReActAgent.forSessions(null, null);", l2);
        probe(probes, jar, "Duplex", "Object x = com.openjiuwen.core.duplexagent.DuplexReActAgent.class;", deviceOrL2);
        probe(probes, jar, "MultiAgent", "Object x = com.openjiuwen.jni.JniMultiAgent.class;", deviceOrL2);
        probe(probes, jar, "AgentTeam", "Object x = com.openjiuwen.jni.JniAgentTeamRuntime.class;", deviceOrL2);
        probe(probes, jar, "RetiredLocalInput", "Object x = com.openjiuwen.jni.JniLocalInput.class;", false);
        probe(probes, jar, "DuplexTurns", "Object x = com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime.class;", false);
        probe(probes, jar, "DuplexVoice", "Object x = com.openjiuwen.core.duplexagent.DuplexVoiceRuntime.class;", false);
        probe(probes, jar, "DuplexSession", "Object x = com.openjiuwen.jni.JniSession.class;", deviceOrL2);
        probe(probes, jar, "LocalSession", "com.openjiuwen.core.duplexagent.DuplexReActAgent a = null;"
                + " a.forSessions(0, 0).openSession(a.scope(\"s\"), java.util.Map.of());", deviceOrL2);
        probe(probes, jar, "VoiceEvaluation", "com.openjiuwen.core.duplexagent.api.session.SessionApi.ObservedSession s = null;"
                + " s.evaluate(null); s.submit(null);", deviceOrL2);
        probe(probes, jar, "VoiceRace", "com.openjiuwen.core.duplexagent.DuplexReActAgent a = null;"
                + " a.bind(null, \"u\", java.util.Map.of(), new byte[2], \"{}\", event -> null, round -> null);", deviceOrL2);
        probe(probes, jar, "RetiredDuplexTask", "Object x = com.openjiuwen.jni.JniDuplexTaskExecutor.class;", false);
        probe(probes, jar, "WorkflowSession", "new com.openjiuwen.core.session.AgentSessionApi().createWorkflowSession();", l2);
        probe(probes, jar, "WorkflowBridge", "com.openjiuwen.jni.JniRunner.nativeGenerateWorkflowKey(\"a\", \"b\");", l2);
        probe(probes, jar, "ServerCard", "com.openjiuwen.jni.JniA2aClient.buildJsonRpcCard(null);", l2);
        probe(probes, jar, "Server", "Object x = com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer.class;", l2);
    }


    private static void verifyReferences(
            InputStream bytes, String name, Map<String, Integer> tiers, Profile profile) throws IOException {
        // 检查常量池中的类型、方法签名、泛型及反射类名，防止共享类仍在运行时解析已裁掉的类型。
        // 使用 JDK class 文件格式读取，不需要加载类，因此不会触发 static 块或尝试加载 Android so。
        try (DataInputStream data = new DataInputStream(bytes)) {
            if (data.readInt() != 0xcafebabe) {
                throw new IllegalStateException("Invalid class: " + name);
            }
            data.readUnsignedShort();
            if (data.readUnsignedShort() != 61) {
                throw new IllegalStateException("Expected Java 17 bytecode: " + name);
            }
            int count = data.readUnsignedShort();
            for (int i = 1; i < count; i++) {
                i = scanConstantPoolEntry(data, i, name, tiers, profile);
            }
        }
    }

    /** 读一个常量池项并校验其中的 UTF8 引用；返回 LONG/DOUBLE 额外占位后的下标。 */
    private static int scanConstantPoolEntry(DataInputStream data, int i, String name,
            Map<String, Integer> tiers, Profile profile) throws IOException {
        int tag = data.readUnsignedByte();
        switch (tag) {
            case 1 -> checkClassReferences(data.readUTF().replace('.', '/'), name, tiers, profile);
            case 3, 4, 9, 10, 11, 12, 17, 18 -> data.skipNBytes(4);
            case 5, 6 -> {
                data.skipNBytes(8);
                i++;
            }
            case 7, 8, 16, 19, 20 -> data.skipNBytes(2);
            case 15 -> data.skipNBytes(3);
            default -> throw new IllegalStateException("Unknown constant pool tag " + tag + " in " + name);
        }
        return i;
    }

    /** 校验 UTF8 常量里引用到的类都在档位允许范围内。 */
    private static void checkClassReferences(String utf8, String name,
            Map<String, Integer> tiers, Profile profile) {
        var references = CLASS_REFERENCE.matcher(utf8);
        while (references.find()) {
            String owner = references.group().split("\\$", 2)[0];
            String path = owner + ".java";
            Integer required = tiers.get(path);
            if (required != null && !profile.includes(path)) {
                throw new IllegalStateException(name + " references excluded API: " + owner);
            }
        }
    }


    private static void probe(Path directory, Path jar, String name, String body, boolean supported) throws IOException {
        Path source = directory.resolve(name + ".java");
        Files.writeString(source, "class " + name + " { void check() throws Exception { " + body + " } }");
        var messages = new java.io.ByteArrayOutputStream();
        int status = ToolProvider.getSystemJavaCompiler().run(null, messages, messages,
                "--release", "17", "-proc:none", "-classpath", jar.toString(), "-d", directory.toString(), source.toString());
        if ((status == 0) != supported) throw new IllegalStateException(name + " consumer check failed: " + messages.toString(StandardCharsets.UTF_8));
    }

    private static void nativeStamp(String operation, Path library, String config) throws Exception {
        // 元数据同时绑定配置与 so 内容；切换配置后 --skip-native 必须拒绝旧库，不能拼装出混合档位 AAR。
        Path stamp = library.resolveSibling(library.getFileName() + ".build-config");
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        try (var input = Files.newInputStream(library)) {
            byte[] buffer = new byte[65536];
            for (int n; (n = input.read(buffer)) != -1;) digest.update(buffer, 0, n);
        }
        String expected = config + "\n" + HexFormat.of().formatHex(digest.digest()) + "\n";
        if ("stamp".equals(operation)) Files.writeString(stamp, expected);
        else if (!Files.exists(stamp) || !Files.readString(stamp).equals(expected)) {
            throw new IllegalStateException("Native artifact/config mismatch; rebuild without --skip-native: " + library);
        }
    else {
        // 其余情况不处理
    }
}
}
