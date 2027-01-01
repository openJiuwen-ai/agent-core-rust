package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** LocalShellOperation 参数取值用例（@MethodSource 驱动） */

class LocalShellOperationApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "command", "\"abc\"", "F"),
            Arguments.of("TC_0002", "command", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "command", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "command", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "command", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "command", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "command", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "command", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "command", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "command", "\"a\"", "B"),
            Arguments.of("TC_0011", "command", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "command", "\"\"", "O"),
            Arguments.of("TC_0013", "command", "null", "O"),
            Arguments.of("TC_0014", "command", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "cwd", "\"abc\"", "F"),
            Arguments.of("TC_0016", "cwd", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0017", "cwd", "\"a12b\"", "F"),
            Arguments.of("TC_0018", "cwd", "\"aa@#12\"", "F"),
            Arguments.of("TC_0019", "cwd", "\"中文值\"", "F"),
            Arguments.of("TC_0020", "cwd", "\"emoji😀\"", "F"),
            Arguments.of("TC_0021", "cwd", "\"../../etc\"", "F"),
            Arguments.of("TC_0022", "cwd", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0023", "cwd", "\"a\\nb\"", "F"),
            Arguments.of("TC_0024", "cwd", "\"a\"", "B"),
            Arguments.of("TC_0025", "cwd", "\"a\"×256", "B"),
            Arguments.of("TC_0026", "cwd", "\"\"", "O"),
            Arguments.of("TC_0027", "cwd", "null", "O"),
            Arguments.of("TC_0028", "cwd", "\"a\"×257", "N")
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
        // 真实接线：executeCmd 用返回值表达错误、不抛异常，真正传 value。
        var op = new com.openjiuwen.core.sysop.SysOperation(
            com.openjiuwen.core.sysop.SysOperationCard.builder().id("v1").name("n").description("d")
                .mode(com.openjiuwen.core.sysop.OperationMode.LOCAL).build()).shell();
        if (param.startsWith("command")) {
            op.executeCmd(value == null ? null : (String) value, null, 5, java.util.Map.of(), java.util.Map.of());
        } else {
            op.executeCmd("echo hi", value == null ? null : (String) value, 5, java.util.Map.of(), java.util.Map.of());
        }
    }

}
