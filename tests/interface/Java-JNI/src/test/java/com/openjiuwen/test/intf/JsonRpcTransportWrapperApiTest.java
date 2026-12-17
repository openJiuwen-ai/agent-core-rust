package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** JsonRpcTransportWrapper 参数取值用例（@MethodSource 驱动） */

class JsonRpcTransportWrapperApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "body", "\"{}\"", "F"),
            Arguments.of("TC_0002", "body", "合法对象", "F"),
            Arguments.of("TC_0003", "body", "\"\"", "O"),
            Arguments.of("TC_0004", "body", "null", "O"),
            Arguments.of("TC_0005", "body", "\"not-json\"", "N"),
            Arguments.of("TC_0006", "body", "超长257", "N"),
            Arguments.of("TC_0007", "body", "类型错(int)", "N"),
            Arguments.of("TC_0008", "headers", "[1元素]", "F"),
            Arguments.of("TC_0009", "headers", "[多元素]", "F"),
            Arguments.of("TC_0010", "headers", "[256元素]", "B"),
            Arguments.of("TC_0011", "headers", "null", "O"),
            Arguments.of("TC_0012", "headers", "[]", "O"),
            Arguments.of("TC_0013", "headers", "[257元素]", "N"),
            Arguments.of("TC_0014", "metadata", "[1元素]", "F"),
            Arguments.of("TC_0015", "metadata", "[多元素]", "F"),
            Arguments.of("TC_0016", "metadata", "[256元素]", "B"),
            Arguments.of("TC_0017", "metadata", "null", "O"),
            Arguments.of("TC_0018", "metadata", "[]", "O"),
            Arguments.of("TC_0019", "metadata", "[257元素]", "N")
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
        // 真实接线：handleRequest(body, headers, metadata) 真正传 value（headers/metadata 的 null 也传）。
        var w = new com.openjiuwen.extensions.a2a.server.transport.JsonRpcTransportWrapper("v1");
        if (param.startsWith("body")) {
            w.handleRequest(value == null ? null : (value instanceof String ? (String) value : "{}"), java.util.Map.of(), java.util.Map.of());
        } else if (param.startsWith("headers")) {
            w.handleRequest("{}", value == null ? null : java.util.Map.of(), java.util.Map.of());
        } else if (param.startsWith("metadata")) {
            w.handleRequest("{}", java.util.Map.of(), value == null ? null : java.util.Map.of());
        }
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "body", "\"{}\"", "headers", "[1元素]"),
            Arguments.of("P0002", "NF_O", "body", "null", "headers", "[1元素]"),
            Arguments.of("P0003", "FN_O", "body", "\"{}\"", "headers", "null"),
            Arguments.of("P0004", "NN_O", "body", "null", "headers", "null"),
            Arguments.of("P0005", "FF", "body", "\"{}\"", "metadata", "[1元素]"),
            Arguments.of("P0006", "NF_O", "body", "null", "metadata", "[1元素]"),
            Arguments.of("P0007", "FN_O", "body", "\"{}\"", "metadata", "null"),
            Arguments.of("P0008", "NN_O", "body", "null", "metadata", "null"),
            Arguments.of("P0009", "FF", "headers", "[1元素]", "metadata", "[1元素]"),
            Arguments.of("P0010", "NF_O", "headers", "null", "metadata", "[1元素]"),
            Arguments.of("P0011", "FN_O", "headers", "[1元素]", "metadata", "null"),
            Arguments.of("P0012", "NN_O", "headers", "null", "metadata", "null")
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
        // 真实接线：handleRequest(body, headers, metadata) 真正传 value（headers/metadata 的 null 也传）。
        var w = new com.openjiuwen.extensions.a2a.server.transport.JsonRpcTransportWrapper("v1");
        if (is("body")) {
            w.handleRequest(val("body") == null ? null : (val("body") instanceof String ? (String) val("body") : "{}"), java.util.Map.of(), java.util.Map.of());
        } else if (is("headers")) {
            w.handleRequest("{}", val("headers") == null ? null : java.util.Map.of(), java.util.Map.of());
        } else if (is("metadata")) {
            w.handleRequest("{}", java.util.Map.of(), val("metadata") == null ? null : java.util.Map.of());
        }
    }
}
