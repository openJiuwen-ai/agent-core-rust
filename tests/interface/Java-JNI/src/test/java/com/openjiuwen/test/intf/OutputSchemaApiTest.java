package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** OutputSchema 参数取值用例（@MethodSource 驱动） */

class OutputSchemaApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "type", "\"abc\"", "F"),
            Arguments.of("TC_0002", "type", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "type", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "type", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "type", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "type", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "type", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "type", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "type", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "type", "\"a\"", "B"),
            Arguments.of("TC_0011", "type", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "type", "\"\"", "O"),
            Arguments.of("TC_0013", "type", "null", "O"),
            Arguments.of("TC_0014", "type", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "index", "-100", "F"),
            Arguments.of("TC_0016", "index", "0", "F"),
            Arguments.of("TC_0017", "index", "99", "F"),
            Arguments.of("TC_0018", "index", "-2147483648", "B"),
            Arguments.of("TC_0019", "index", "2147483647", "B"),
            Arguments.of("TC_0020", "payload", "\"v\"字符串", "F"),
            Arguments.of("TC_0021", "payload", "数字123", "F"),
            Arguments.of("TC_0022", "payload", "Map对象", "F"),
            Arguments.of("TC_0023", "payload", "JSON对象", "F"),
            Arguments.of("TC_0024", "payload", "null", "O"),
            Arguments.of("TC_0025", "payload", "类型错(不兼容对象)", "N"),
            Arguments.of("TC_0026", "payload", "类型错(float)", "N"),
            Arguments.of("TC_0027", "payload", "类型错(bool)", "N"),
            Arguments.of("TC_0028", "payload", "类型错(array)", "N")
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
        // 真实接线：构造器 OutputSchema(type, index, payload)，type 的 null 也传。
        String type = "valid"; int index = 1; Object payload = "p";
        if (param.startsWith("type")) type = value == null ? null : (String) value;
        else if (param.startsWith("index") && value instanceof Number) index = ((Number) value).intValue();
        else if (param.startsWith("payload")) payload = value;
        new com.openjiuwen.core.session.stream.OutputSchema(type, index, payload);
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "type", "\"abc\"", "index", "-100"),
            Arguments.of("P0002", "NF_O", "type", "null", "index", "-100"),
            Arguments.of("P0003", "FF", "type", "\"abc\"", "payload", "\"v\"字符串"),
            Arguments.of("P0004", "NF_O", "type", "null", "payload", "\"v\"字符串"),
            Arguments.of("P0005", "FN_O", "type", "\"abc\"", "payload", "null"),
            Arguments.of("P0006", "NN_O", "type", "null", "payload", "null"),
            Arguments.of("P0007", "FF", "index", "-100", "payload", "\"v\"字符串"),
            Arguments.of("P0008", "FN_O", "index", "-100", "payload", "null")
        );
    }

    private String pp1; private Object vv1; private String pp2; private Object vv2;
    private boolean is(String prefix) { return (pp1 != null && pp1.startsWith(prefix)) || (pp2 != null && pp2.startsWith(prefix)); }
    private Object val(String prefix) { return (pp1 != null && pp1.startsWith(prefix)) ? vv1 : vv2; }

    @ParameterizedTest(name = "{0}")
    @MethodSource("pairCases")
    void pairCombo(String tcId, String combo, String p1, String v1s, String p2, String v2s) {
        this.pp1 = p1; this.vv1 = com.openjiuwen.testkit.TestValues.resolve(v1s);
        this.pp2 = p2; this.vv2 = com.openjiuwen.testkit.TestValues.resolve(v2s);
        if ("FF".equals(combo) || combo.endsWith("_O")) {
            Assertions.assertDoesNotThrow(() -> invokePair(p1, vv1, p2, vv2), tcId);
        } else {
            Assertions.assertThrows(RuntimeException.class, () -> invokePair(p1, vv1, p2, vv2), tcId);
        }
    }

    private void invokePair(String p1, Object v1, String p2, Object v2) {
        // 真实接线：构造器 OutputSchema(type, index, payload)，type 的 null 也传。
        String type = "valid"; int index = 1; Object payload = "p";
        if (is("type")) type = val("type") == null ? null : (String) val("type");
        if (is("index") && val("index") instanceof Number) index = ((Number) val("index")).intValue();
        if (is("payload")) payload = val("payload");
        new com.openjiuwen.core.session.stream.OutputSchema(type, index, payload);
    }
}
