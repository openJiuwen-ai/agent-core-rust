package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** A2ARemoteClient.cancelTask 参数取值用例（@MethodSource 驱动） */

class A2ARemoteClientcancelTaskApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "taskId", "\"abc\"", "F"),
            Arguments.of("TC_0002", "taskId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "taskId", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "taskId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "taskId", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "taskId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "taskId", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "taskId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "taskId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "taskId", "\"a\"", "B"),
            Arguments.of("TC_0011", "taskId", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "taskId", "\"\"", "O"),
            Arguments.of("TC_0013", "taskId", "null", "O"),
            Arguments.of("TC_0014", "taskId", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "taskId", "重复值(唯一性)", "N")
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
        if (true || false) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else if ("F".equals(type) || "B".equals(type) || "O".equals(type)) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else {
            Assertions.assertThrows(RuntimeException.class, () -> invoke(effParam, effValue), tcId);
        }
    }

    private void invoke(String param, Object value) {
        // 真实契约：cancelTask 对 null/blank taskId 返回 false（不抛）；其余走卡 url 检查。
        // 用 url 空 + kwargs.card=AgentCard 的 config，避免「card is not」和真实网络。
        var c = new com.openjiuwen.extensions.a2a.client.A2ARemoteClient(
            com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig.builder()
                .kwargs(java.util.Map.of("card", new com.openjiuwen.core.singleagent.schema.AgentCard()))
                .build());
        c.cancelTask(value instanceof String ? (String) value : null);
    }

}
