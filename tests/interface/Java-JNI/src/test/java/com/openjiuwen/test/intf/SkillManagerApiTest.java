package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** SkillManager 参数取值用例（@MethodSource 驱动） */

class SkillManagerApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "sysOperationId", "\"abc\"", "F"),
            Arguments.of("TC_0002", "sysOperationId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "sysOperationId", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "sysOperationId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "sysOperationId", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "sysOperationId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "sysOperationId", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "sysOperationId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "sysOperationId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "sysOperationId", "\"a\"", "B"),
            Arguments.of("TC_0011", "sysOperationId", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "sysOperationId", "\"\"", "O"),
            Arguments.of("TC_0013", "sysOperationId", "null", "O"),
            Arguments.of("TC_0014", "sysOperationId", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "sysOperationId", "重复值(唯一性)", "N")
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
        // 真实接线：构造器 SkillManager(sysOperationId) 不校验（直接赋值），真正传 value。
        new com.openjiuwen.core.singleagent.skills.SkillManager(value == null ? null : (String) value);
    }

}
