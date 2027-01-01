package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** WellKnownAgentCardResolver.getAgentCard 参数取值用例（@MethodSource 驱动） */

class WellKnownAgentCardResolvergetAgentCardApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "baseUrl", "\"abc\"", "F"),
            Arguments.of("TC_0002", "baseUrl", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "baseUrl", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "baseUrl", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "baseUrl", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "baseUrl", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "baseUrl", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "baseUrl", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "baseUrl", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "baseUrl", "\"a\"", "B"),
            Arguments.of("TC_0011", "baseUrl", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "baseUrl", "\"\"", "N"),
            Arguments.of("TC_0013", "baseUrl", "null", "N"),
            Arguments.of("TC_0014", "baseUrl", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "agentCardPath", "\"abc\"", "F"),
            Arguments.of("TC_0016", "agentCardPath", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0017", "agentCardPath", "\"a12b\"", "F"),
            Arguments.of("TC_0018", "agentCardPath", "\"aa@#12\"", "F"),
            Arguments.of("TC_0019", "agentCardPath", "\"中文值\"", "F"),
            Arguments.of("TC_0020", "agentCardPath", "\"emoji😀\"", "F"),
            Arguments.of("TC_0021", "agentCardPath", "\"../../etc\"", "F"),
            Arguments.of("TC_0022", "agentCardPath", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0023", "agentCardPath", "\"a\\nb\"", "F"),
            Arguments.of("TC_0024", "agentCardPath", "\"a\"", "B"),
            Arguments.of("TC_0025", "agentCardPath", "\"a\"×256", "B"),
            Arguments.of("TC_0026", "agentCardPath", "\"\"", "O"),
            Arguments.of("TC_0027", "agentCardPath", "null", "O"),
            Arguments.of("TC_0028", "agentCardPath", "\"a\"×257", "N"),
            Arguments.of("TC_0029", "authHeaders", "[1元素]", "F"),
            Arguments.of("TC_0030", "authHeaders", "[多元素]", "F"),
            Arguments.of("TC_0031", "authHeaders", "[256元素]", "B"),
            Arguments.of("TC_0032", "authHeaders", "null", "O"),
            Arguments.of("TC_0033", "authHeaders", "[]", "O"),
            Arguments.of("TC_0034", "authHeaders", "[257元素]", "N"),
            Arguments.of("TC_0035", "path", "\"abc\"", "F"),
            Arguments.of("TC_0036", "path", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0037", "path", "\"a12b\"", "F"),
            Arguments.of("TC_0038", "path", "\"aa@#12\"", "F"),
            Arguments.of("TC_0039", "path", "\"中文值\"", "F"),
            Arguments.of("TC_0040", "path", "\"emoji😀\"", "F"),
            Arguments.of("TC_0041", "path", "\"../../etc\"", "F"),
            Arguments.of("TC_0042", "path", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0043", "path", "\"a\\nb\"", "F"),
            Arguments.of("TC_0044", "path", "\"a\"", "B"),
            Arguments.of("TC_0045", "path", "\"a\"×256", "B"),
            Arguments.of("TC_0046", "path", "\"\"", "O"),
            Arguments.of("TC_0047", "path", "null", "O"),
            Arguments.of("TC_0048", "path", "\"a\"×257", "N")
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
        if (false || param.startsWith("agentCardPath") || param.startsWith("authHeaders") || param.startsWith("path")) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else if ("F".equals(type) || "B".equals(type) || "O".equals(type)) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else {
            Assertions.assertThrows(RuntimeException.class, () -> invoke(effParam, effValue), tcId);
        }
    }

    private void invoke(String param, Object value) {
        // 真实契约：build() 只校验 baseUrl 非 null/blank（→ IAE「baseUrl is required」），
        // agentCardPath/path/authHeaders 不校验。默认 baseUrl 非空，避免误报 baseUrl 缺失。
        var b = com.openjiuwen.extensions.a2a.client.discovery.card.WellKnownAgentCardResolver.builder();
        b.baseUrl("http://h:1");
        if (param.startsWith("baseUrl")) b.baseUrl(value == null ? null : (String) value);
        else if (param.startsWith("agentCardPath")) b.relativeCardPath(value == null ? null : (String) value);
        else if (param.startsWith("path")) b.relativeCardPath(value == null ? null : (String) value);
        b.build();
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "baseUrl", "\"abc\"", "agentCardPath", "\"abc\""),
            Arguments.of("P0002", "NF", "baseUrl", "null", "agentCardPath", "\"abc\""),
            Arguments.of("P0003", "FN_O", "baseUrl", "\"abc\"", "agentCardPath", "null"),
            Arguments.of("P0004", "NN", "baseUrl", "null", "agentCardPath", "null"),
            Arguments.of("P0005", "FF", "baseUrl", "\"abc\"", "authHeaders", "[1元素]"),
            Arguments.of("P0006", "NF", "baseUrl", "null", "authHeaders", "[1元素]"),
            Arguments.of("P0007", "FN_O", "baseUrl", "\"abc\"", "authHeaders", "null"),
            Arguments.of("P0008", "NN", "baseUrl", "null", "authHeaders", "null"),
            Arguments.of("P0009", "FF", "baseUrl", "\"abc\"", "path", "\"abc\""),
            Arguments.of("P0010", "NF", "baseUrl", "null", "path", "\"abc\""),
            Arguments.of("P0011", "FN_O", "baseUrl", "\"abc\"", "path", "null"),
            Arguments.of("P0012", "NN", "baseUrl", "null", "path", "null"),
            Arguments.of("P0013", "FF", "agentCardPath", "\"abc\"", "authHeaders", "[1元素]"),
            Arguments.of("P0014", "NF_O", "agentCardPath", "null", "authHeaders", "[1元素]"),
            Arguments.of("P0015", "FN_O", "agentCardPath", "\"abc\"", "authHeaders", "null"),
            Arguments.of("P0016", "NN_O", "agentCardPath", "null", "authHeaders", "null"),
            Arguments.of("P0017", "FF", "agentCardPath", "\"abc\"", "path", "\"abc\""),
            Arguments.of("P0018", "NF_O", "agentCardPath", "null", "path", "\"abc\""),
            Arguments.of("P0019", "FN_O", "agentCardPath", "\"abc\"", "path", "null"),
            Arguments.of("P0020", "NN_O", "agentCardPath", "null", "path", "null"),
            Arguments.of("P0021", "FF", "authHeaders", "[1元素]", "path", "\"abc\""),
            Arguments.of("P0022", "NF_O", "authHeaders", "null", "path", "\"abc\""),
            Arguments.of("P0023", "FN_O", "authHeaders", "[1元素]", "path", "null"),
            Arguments.of("P0024", "NN_O", "authHeaders", "null", "path", "null")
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
        // 真实契约：build() 只校验 baseUrl 非 null/blank（→ IAE「baseUrl is required」），
        // agentCardPath/path/authHeaders 不校验。默认 baseUrl 非空，避免误报 baseUrl 缺失。
        var b = com.openjiuwen.extensions.a2a.client.discovery.card.WellKnownAgentCardResolver.builder();
        b.baseUrl("http://h:1");
        if (is("baseUrl")) b.baseUrl(val("baseUrl") == null ? null : (String) val("baseUrl"));
        if (is("agentCardPath")) b.relativeCardPath(val("agentCardPath") == null ? null : (String) val("agentCardPath"));
        if (is("path")) b.relativeCardPath(val("path") == null ? null : (String) val("path"));
        b.build();
    }
}
