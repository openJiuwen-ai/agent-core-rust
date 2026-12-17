package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** LocalCodeOperation 参数取值用例（@MethodSource 驱动） */

class LocalCodeOperationApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "code", "\"abc\"", "F"),
            Arguments.of("TC_0002", "code", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "code", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "code", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "code", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "code", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "code", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "code", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "code", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "code", "\"a\"", "B"),
            Arguments.of("TC_0011", "code", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "code", "\"\"", "O"),
            Arguments.of("TC_0013", "code", "null", "O"),
            Arguments.of("TC_0014", "code", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "language", "\"abc\"", "F"),
            Arguments.of("TC_0016", "language", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0017", "language", "\"a12b\"", "F"),
            Arguments.of("TC_0018", "language", "\"aa@#12\"", "F"),
            Arguments.of("TC_0019", "language", "\"中文值\"", "F"),
            Arguments.of("TC_0020", "language", "\"emoji😀\"", "F"),
            Arguments.of("TC_0021", "language", "\"../../etc\"", "F"),
            Arguments.of("TC_0022", "language", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0023", "language", "\"a\\nb\"", "F"),
            Arguments.of("TC_0024", "language", "\"a\"", "B"),
            Arguments.of("TC_0025", "language", "\"a\"×256", "B"),
            Arguments.of("TC_0026", "language", "\"\"", "O"),
            Arguments.of("TC_0027", "language", "null", "O"),
            Arguments.of("TC_0028", "language", "\"a\"×257", "N")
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
        // 真实接线：executeCode 用返回值表达错误、不抛异常，真正传 value。
        // code 的取值都是无效代码（"abc" 等），native 执行返回错误不抛；null/空/超长 → failure（缺校验）。
        var op = new com.openjiuwen.core.sysop.SysOperation(
            com.openjiuwen.core.sysop.SysOperationCard.builder().id("v1").name("n").description("d")
                .mode(com.openjiuwen.core.sysop.OperationMode.LOCAL).build()).code();
        if (param.startsWith("code")) {
            op.executeCode(value == null ? null : (String) value, "python", 5, java.util.Map.of(), java.util.Map.of());
        } else {
            op.executeCode("print('x')", value == null ? null : (String) value, 5, java.util.Map.of(), java.util.Map.of());
        }
    }

}
