package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** A2ARemoteClient.start/stop 参数取值用例（@MethodSource 驱动） */

class A2ARemoteClientstartstopApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of("config", "RemoteClientConfig", "card", "AgentCard");

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "config", "合法对象", "F"),
            Arguments.of("TC_0002", "config", "null", "N"),
            Arguments.of("TC_0003", "card", "合法对象", "F"),
            Arguments.of("TC_0004", "card", "null", "N")
        );
    }

    @ParameterizedTest(name = "{0}")
    @MethodSource("cases")
    void parameterValue(String tcId, String param, String rawValue, String type) {
        Object raw = com.openjiuwen.testkit.TestValues.resolve(rawValue);
        final String effParam;
        final Object effValue;
        if (param.contains(".")) {
            int d = param.indexOf('.');
            String parent = param.substring(0, d);
            String leaf = param.substring(d + 1);
            String st = STRUCT_TYPE.get(parent);
            if (st != null) {
                effParam = parent;
                effValue = StructBuilder.build(st, leaf, raw);
            } else {
                effParam = param;
                effValue = raw;
            }
        } else {
            effParam = param;
            effValue = raw;
        }
        if (false || false) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else if ("F".equals(type) || "B".equals(type) || "O".equals(type)) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else {
            Assertions.assertThrows(RuntimeException.class, () -> invoke(effParam, effValue), tcId);
        }
    }

    private void invoke(String param, Object value) {
        // 真实契约：构造器只校验 config.kwargs.card / 显式 card 是否为 AgentCard（resolveCard instanceof）。
        // config 的 id/version/name/... 是纯 POJO 字段、无校验，故不展开叶子，只测整体合法/null。
        if (param.startsWith("config")) {
            com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig cfg;
            if (value == null) {
                cfg = null;   // null → resolveCard(null,null) 返回 null → IAE "card is not openjiuwen agent card"
            } else if (value instanceof com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig) {
                cfg = (com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig) value;
            } else {
                cfg = com.openjiuwen.testkit.StructBuilder.validRemoteClientConfig();  // kwargs 挂合法 AgentCard
            }
            new com.openjiuwen.extensions.a2a.client.A2ARemoteClient(cfg);
        } else {
            // 显式 card 参数：2 参构造器 A2ARemoteClient(config, card)。
            // 注意被测契约：resolveCard(config, explicitCard) 显式 card 优先，否则回退 config.kwargs.card。
            // 用 kwargs 不含 card 的「裸 config」，避免回退掩盖显式 null 的校验。
            com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig bareCfg =
                com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig.builder()
                    .id("v1").url("http://h:1/a2a/").build();
            new com.openjiuwen.extensions.a2a.client.A2ARemoteClient(
                bareCfg,
                value == null ? null : new com.openjiuwen.core.singleagent.schema.AgentCard());
        }
    }

}
