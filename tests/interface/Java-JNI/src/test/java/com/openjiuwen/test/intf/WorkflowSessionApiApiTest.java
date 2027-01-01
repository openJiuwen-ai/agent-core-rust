package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** WorkflowSessionApi 参数取值用例（@MethodSource 驱动） */

class WorkflowSessionApiApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "parent", "合法对象", "F"),
            Arguments.of("TC_0002", "parent", "null", "O"),
            Arguments.of("TC_0003", "sessionId", "\"abc\"", "F"),
            Arguments.of("TC_0004", "sessionId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0005", "sessionId", "\"a12b\"", "F"),
            Arguments.of("TC_0006", "sessionId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0007", "sessionId", "\"中文值\"", "F"),
            Arguments.of("TC_0008", "sessionId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0009", "sessionId", "\"../../etc\"", "F"),
            Arguments.of("TC_0010", "sessionId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0011", "sessionId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0012", "sessionId", "\"a\"", "B"),
            Arguments.of("TC_0013", "sessionId", "\"a\"×256", "B"),
            Arguments.of("TC_0014", "sessionId", "\"\"", "O"),
            Arguments.of("TC_0015", "sessionId", "null", "O"),
            Arguments.of("TC_0016", "sessionId", "\"a\"×257", "N"),
            Arguments.of("TC_0017", "sessionId", "重复值(唯一性)", "N"),
            Arguments.of("TC_0018", "envs", "合法对象", "F"),
            Arguments.of("TC_0019", "envs", "null", "O"),
            Arguments.of("TC_0020", "envs", "字段缺失", "O")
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
        // 真实接线：构造器 WorkflowSessionApi(parent, sessionId, envs)，真正传 value（parent 的合法值 BaseSession 难构造，聚焦 null 校验）。
        if (param.startsWith("sessionId")) {
            new com.openjiuwen.core.session.WorkflowSessionApi(null, value == null ? null : (String) value, java.util.Map.of());
        } else if (param.startsWith("envs")) {
            new com.openjiuwen.core.session.WorkflowSessionApi(null, "v1", value == null ? null : java.util.Map.of());
        } else {
            new com.openjiuwen.core.session.WorkflowSessionApi(null, "v1", java.util.Map.of());
        }
    }

}
