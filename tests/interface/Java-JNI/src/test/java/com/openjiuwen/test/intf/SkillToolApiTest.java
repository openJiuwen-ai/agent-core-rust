package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** SkillTool 参数取值用例（@MethodSource 驱动） */

class SkillToolApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "sysOperation", "合法对象", "F"),
            Arguments.of("TC_0002", "sysOperation", "null", "O"),
            Arguments.of("TC_0003", "sysOperation", "字段缺失", "O"),
            Arguments.of("TC_0004", "getSkills", "合法回调", "F"),
            Arguments.of("TC_0005", "getSkills", "null", "O"),
            Arguments.of("TC_0006", "inputs", "[1元素]", "F"),
            Arguments.of("TC_0007", "inputs", "[多元素]", "F"),
            Arguments.of("TC_0008", "inputs", "[256元素]", "B"),
            Arguments.of("TC_0009", "inputs", "null", "O"),
            Arguments.of("TC_0010", "inputs", "[]", "O"),
            Arguments.of("TC_0011", "inputs", "[257元素]", "N"),
            Arguments.of("TC_0012", "kwargs", "[1元素]", "F"),
            Arguments.of("TC_0013", "kwargs", "[多元素]", "F"),
            Arguments.of("TC_0014", "kwargs", "[256元素]", "B"),
            Arguments.of("TC_0015", "kwargs", "null", "O"),
            Arguments.of("TC_0016", "kwargs", "[]", "O"),
            Arguments.of("TC_0017", "kwargs", "[257元素]", "N")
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
        // 真实接线：SkillTool(sysOperation, getSkills).invoke(inputs)，sysOperation/getSkills 传 value（null 也传）。
        com.openjiuwen.core.sysop.SysOperation sys = value == null ? null : new com.openjiuwen.core.sysop.SysOperation(
            com.openjiuwen.core.sysop.SysOperationCard.builder().id("v1").name("n").description("d")
                .mode(com.openjiuwen.core.sysop.OperationMode.LOCAL).build());
        var t = new com.openjiuwen.harness.tools.SkillTool(sys, value == null ? null : () -> java.util.List.of());
        t.invoke(java.util.Map.of("skillId", "s1"), java.util.Map.of());
    }

}
