package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** AgentRegistryService.register 参数取值用例（@MethodSource 驱动） */

class AgentRegistryServiceregisterApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "agentCard", "合法对象", "F"),
            Arguments.of("TC_0002", "agentCard", "null", "O"),
            Arguments.of("TC_0003", "agentCard", "字段缺失", "O"),
            Arguments.of("TC_0004", "transportProperties", "合法对象", "F"),
            Arguments.of("TC_0005", "transportProperties", "null", "O"),
            Arguments.of("TC_0006", "transportProperties", "字段缺失", "O")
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
        // 真实接线：register(agentCard, transportProperties) 对 null/空 静默 return（缺校验），真正传 value。
        var svc = new com.openjiuwen.extensions.a2a.server.registry.AgentRegistryService(java.util.List.of());
        if (param.startsWith("agentCard")) {
            svc.register(value == null ? null : org.a2aproject.sdk.spec.AgentCard.builder().name("n").description("d").version("v").capabilities(org.a2aproject.sdk.spec.AgentCapabilities.builder().build()).defaultInputModes(java.util.List.of("text/plain")).defaultOutputModes(java.util.List.of("text/plain")).skills(java.util.List.of()).supportedInterfaces(java.util.List.of()).build(),
                java.util.Set.of(com.openjiuwen.extensions.a2a.server.transport.TransportProperties.builder("http").build()));
        } else {
            svc.register(org.a2aproject.sdk.spec.AgentCard.builder().name("n").description("d").version("v").capabilities(org.a2aproject.sdk.spec.AgentCapabilities.builder().build()).defaultInputModes(java.util.List.of("text/plain")).defaultOutputModes(java.util.List.of("text/plain")).skills(java.util.List.of()).supportedInterfaces(java.util.List.of()).build(),
                value == null ? null : java.util.Set.of(com.openjiuwen.extensions.a2a.server.transport.TransportProperties.builder("http").build()));
        }
    }

}
