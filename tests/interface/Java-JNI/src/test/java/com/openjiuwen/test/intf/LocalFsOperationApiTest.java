package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** LocalFsOperation 参数取值用例（@MethodSource 驱动） */

class LocalFsOperationApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "path", "\"abc\"", "F"),
            Arguments.of("TC_0002", "path", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "path", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "path", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "path", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "path", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "path", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "path", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "path", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "path", "\"a\"", "B"),
            Arguments.of("TC_0011", "path", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "path", "\"\"", "O"),
            Arguments.of("TC_0013", "path", "null", "O"),
            Arguments.of("TC_0014", "path", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "encoding", "\"abc\"", "F"),
            Arguments.of("TC_0016", "encoding", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0017", "encoding", "\"a12b\"", "F"),
            Arguments.of("TC_0018", "encoding", "\"aa@#12\"", "F"),
            Arguments.of("TC_0019", "encoding", "\"中文值\"", "F"),
            Arguments.of("TC_0020", "encoding", "\"emoji😀\"", "F"),
            Arguments.of("TC_0021", "encoding", "\"../../etc\"", "F"),
            Arguments.of("TC_0022", "encoding", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0023", "encoding", "\"a\\nb\"", "F"),
            Arguments.of("TC_0024", "encoding", "\"a\"", "B"),
            Arguments.of("TC_0025", "encoding", "\"a\"×256", "B"),
            Arguments.of("TC_0026", "encoding", "\"\"", "O"),
            Arguments.of("TC_0027", "encoding", "null", "O"),
            Arguments.of("TC_0028", "encoding", "\"a\"×257", "N")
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
        // 真实接线：readFile 用返回值（failure）表达错误、不抛异常，真正传 value。
        // path/encoding 直接传给 native；null/空/超长 → native 返回失败 → failure（不抛 → 缺校验）。
        var op = new com.openjiuwen.core.sysop.SysOperation(
            com.openjiuwen.core.sysop.SysOperationCard.builder().id("v1").name("n").description("d")
                .mode(com.openjiuwen.core.sysop.OperationMode.LOCAL).build()).fs();
        if (param.startsWith("path")) {
            op.readFile(value == null ? null : (String) value, null, null, null, null, null, 0, java.util.Map.of());
        } else {
            op.readFile("", null, null, null, null, value == null ? null : (String) value, 0, java.util.Map.of());
        }
    }

}
