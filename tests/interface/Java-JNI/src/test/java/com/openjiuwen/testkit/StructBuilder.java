package com.openjiuwen.testkit;

/**
 * 结构体叶子字段构造器：按结构体名 + 叶子字段名 + 取值，构造出「该叶子=取值、其余字段取合法默认」的结构体实例。
 * 供参数化测试为嵌套叶子字段（如 card.id）构造父对象用。
 */
public final class StructBuilder {

    private StructBuilder() {}

    // Agent 构造器会全局注册 agent（Rust registry），同一 id 重复注册会抛 "already registered"。
    // 为每个 card 生成唯一 id，避免测试用例间抢注漂移。
    private static final java.util.concurrent.atomic.AtomicInteger CARD_SEQ = new java.util.concurrent.atomic.AtomicInteger();

    public static Object build(String struct, String leaf, Object value) {
        switch (struct) {
            case "AgentCard": return agentCard(leaf, value);
            case "ToolCard": return toolCard(leaf, value);
            case "SysOperationCard": return sysOperationCard(leaf, value);
            case "DeploymentProperties": return deploymentProperties(leaf, value);
            case "RemoteClientConfig": return remoteClientConfig(leaf, value);
            case "ContextEngineConfig": return contextEngineConfig(leaf, value);
            case "LocalWorkConfig": return localWorkConfig(leaf, value);
            case "SandboxGatewayConfig": return sandboxGatewayConfig(leaf, value);
            case "CardSpec": return cardSpec(leaf, value);
            default: return value;
        }
    }

    /**
     * 构造一个「能被 A2ARemoteClient 构造器接受」的合法 config：
     * kwargs.card 挂一个 AgentCard 实例，使其通过 resolveCard 的 instanceof 校验。
     * RemoteClientConfig 的其余字段（id/version/...）是纯 POJO、无校验，随意取值即可。
     */
    public static com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig validRemoteClientConfig() {
        return com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig.builder()
            .id("v1").version("v").name("n").description("d").type("t").topic("tp").url("http://h:1/a2a/")
            .protocol(com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum.MQ)
            .kwargs(java.util.Map.of("card", new com.openjiuwen.core.singleagent.schema.AgentCard()))
            .build();
    }

    static Object agentCard(String leaf, Object v) {
        var c = new com.openjiuwen.core.singleagent.schema.AgentCard();
        c.setId("card-" + CARD_SEQ.incrementAndGet()); c.setName("n"); c.setDescription("d");
        switch (leaf) {
            case "id": c.setId((String) v); break;
            case "name": c.setName((String) v); break;
            case "description": c.setDescription((String) v); break;
            case "inputParams": c.setInputParams(v); break;
            case "outputParams": c.setOutputParams(v); break;
        }
        return c;
    }

    static Object toolCard(String leaf, Object v) {
        var c = new com.openjiuwen.core.foundation.tool.ToolCard();
        c.setId("v1"); c.setName("n"); c.setDescription("d");
        switch (leaf) {
            case "id": c.setId((String) v); break;
            case "name": c.setName((String) v); break;
            case "description": c.setDescription((String) v); break;
            case "inputParams": c.setInputParams(v instanceof java.util.Map ? (java.util.Map<String,Object>) v : java.util.Map.of()); break;
            case "properties": c.setProperties(v instanceof java.util.Map ? (java.util.Map<String,Object>) v : java.util.Map.of()); break;
        }
        return c;
    }

    static Object sysOperationCard(String leaf, Object v) {
        var b = com.openjiuwen.core.sysop.SysOperationCard.builder()
            .id("v1").name("n").description("d")
            .mode(com.openjiuwen.core.sysop.OperationMode.LOCAL);
        switch (leaf) {
            case "id": b.id((String) v); break;
            case "name": b.name((String) v); break;
            case "description": b.description((String) v); break;
            case "mode": try { b.mode(com.openjiuwen.core.sysop.OperationMode.valueOf((String) v)); } catch (Exception e) { /* 非法枚举值留默认 */ } break;
            case "workConfig": b.workConfig(null); break;
            case "gatewayConfig": b.gatewayConfig(null); break;
        }
        return b.build();
    }

    static Object deploymentProperties(String leaf, Object v) {
        String host = "localhost"; int port = 1; String ctx = "/a2a"; boolean sec = false;
        switch (leaf) {
            case "host": host = (String) v; break;
            case "port": port = ((Number) v).intValue(); break;
            case "contextPath": ctx = (String) v; break;
            case "secure": sec = v == null ? false : (Boolean) v; break;
        }
        return new com.openjiuwen.extensions.a2a.server.DeploymentProperties(host, port, ctx, sec);
    }

    static Object remoteClientConfig(String leaf, Object v) {
        var b = com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig.builder()
            .id("v1").version("v").name("n").description("d").type("t").topic("tp").url("u")
            .protocol(com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum.MQ);
        switch (leaf) {
            case "id": b.id((String) v); break;
            case "version": b.version((String) v); break;
            case "name": b.name((String) v); break;
            case "description": b.description((String) v); break;
            case "type": b.type((String) v); break;
            case "topic": b.topic((String) v); break;
            case "url": b.url((String) v); break;
            case "protocol": try { b.protocol(com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum.valueOf((String) v)); } catch (Exception e) { /* 非法枚举值留默认 */ } break;
            case "kwargs": b.kwargs(v instanceof java.util.Map ? (java.util.Map<String,Object>) v : java.util.Map.of()); break;
        }
        return b.build();
    }

    static Object contextEngineConfig(String leaf, Object v) {
        var b = com.openjiuwen.core.context.schema.ContextEngineConfig.builder();
        switch (leaf) {
            case "maxContextMessageNum": b.maxContextMessageNum(((Number) v).intValue()); break;
            case "defaultWindowMessageNum": b.defaultWindowMessageNum(((Number) v).intValue()); break;
            case "defaultWindowRoundNum": b.defaultWindowRoundNum(((Number) v).intValue()); break;
            case "contextWindowTokens": b.contextWindowTokens(((Number) v).intValue()); break;
            case "modelName": b.modelName((String) v); break;
            case "enableKvCacheRelease": b.enableKvCacheRelease(v == null ? false : (Boolean) v); break;
            case "enableReload": b.enableReload(v == null ? false : (Boolean) v); break;
            case "isTiktokenCounterEnabled": b.isTiktokenCounterEnabled(v == null ? false : (Boolean) v); break;
            case "modelContextWindowTokens": b.modelContextWindowTokens(v instanceof java.util.Map ? (java.util.Map<String,Integer>) v : java.util.Map.of()); break;
        }
        return b.build();
    }

    static Object localWorkConfig(String leaf, Object v) {
        var b = com.openjiuwen.core.sysop.config.LocalWorkConfig.builder();
        switch (leaf) {
            case "shellAllowlist": b.shellAllowlist(v instanceof java.util.List ? (java.util.List<String>) v : java.util.List.of()); break;
            case "workDir": b.workDir((String) v); break;
        }
        return b.build();
    }

    static Object sandboxGatewayConfig(String leaf, Object v) {
        var b = com.openjiuwen.core.sysop.config.SandboxGatewayConfig.builder();
        switch (leaf) {
            case "isolation": b.isolation(v); break;
            case "launcherConfig": b.launcherConfig(v); break;
            case "timeoutSeconds": b.timeoutSeconds(((Number) v).intValue()); break;
            case "authHeaders": b.authHeaders(v instanceof java.util.Map ? (java.util.Map<String,String>) v : java.util.Map.of()); break;
            case "authQueryParams": b.authQueryParams(v instanceof java.util.Map ? (java.util.Map<String,String>) v : java.util.Map.of()); break;
        }
        return b.build();
    }

    static Object cardSpec(String leaf, Object v) {
        String name = "n", desc = "d", ver = "v";
        java.util.List<String> di = java.util.List.of(), dout = java.util.List.of();
        switch (leaf) {
            case "name": name = (String) v; break;
            case "description": desc = (String) v; break;
            case "version": ver = (String) v; break;
            case "defaultInputModes": di = (java.util.List<String>) v; break;
            case "defaultOutputModes": dout = (java.util.List<String>) v; break;
            // capabilities/skills 是 org.a2aproject 复杂类型，传 null
        }
        return new com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer.CardSpec(name, desc, ver, di, dout, null, null);
    }
}