package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** SslUtils 参数取值用例（@MethodSource 驱动） */

class SslUtilsApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "verifySwitchEnv", "\"abc\"", "F"),
            Arguments.of("TC_0002", "verifySwitchEnv", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "verifySwitchEnv", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "verifySwitchEnv", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "verifySwitchEnv", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "verifySwitchEnv", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "verifySwitchEnv", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "verifySwitchEnv", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "verifySwitchEnv", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "verifySwitchEnv", "\"a\"", "B"),
            Arguments.of("TC_0011", "verifySwitchEnv", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "verifySwitchEnv", "\"\"", "N"),
            Arguments.of("TC_0013", "verifySwitchEnv", "null", "N"),
            Arguments.of("TC_0014", "verifySwitchEnv", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "sslCertEnv", "\"abc\"", "F"),
            Arguments.of("TC_0016", "sslCertEnv", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0017", "sslCertEnv", "\"a12b\"", "F"),
            Arguments.of("TC_0018", "sslCertEnv", "\"aa@#12\"", "F"),
            Arguments.of("TC_0019", "sslCertEnv", "\"中文值\"", "F"),
            Arguments.of("TC_0020", "sslCertEnv", "\"emoji😀\"", "F"),
            Arguments.of("TC_0021", "sslCertEnv", "\"../../etc\"", "F"),
            Arguments.of("TC_0022", "sslCertEnv", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0023", "sslCertEnv", "\"a\\nb\"", "F"),
            Arguments.of("TC_0024", "sslCertEnv", "\"a\"", "B"),
            Arguments.of("TC_0025", "sslCertEnv", "\"a\"×256", "B"),
            Arguments.of("TC_0026", "sslCertEnv", "\"\"", "O"),
            Arguments.of("TC_0027", "sslCertEnv", "null", "O"),
            Arguments.of("TC_0028", "sslCertEnv", "\"a\"×257", "N"),
            Arguments.of("TC_0029", "triggerValues", "[1元素]", "F"),
            Arguments.of("TC_0030", "triggerValues", "[多元素]", "F"),
            Arguments.of("TC_0031", "triggerValues", "[256元素]", "B"),
            Arguments.of("TC_0032", "triggerValues", "null", "O"),
            Arguments.of("TC_0033", "triggerValues", "[]", "O"),
            Arguments.of("TC_0034", "triggerValues", "[257元素]", "N"),
            Arguments.of("TC_0035", "urlIsHttps", "true", "F"),
            Arguments.of("TC_0036", "urlIsHttps", "false", "F")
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
        // 真实接线：getSslConfig(verifySwitchEnv, sslCertEnv, triggerValues, urlIsHttps) 不抛异常，真正传 value。
        String verifySwitchEnv = "verify"; String sslCertEnv = "cert"; java.util.List<String> triggerValues = java.util.List.of("off"); boolean urlIsHttps = true;
        if (param.startsWith("verifySwitchEnv")) verifySwitchEnv = value == null ? null : (String) value;
        else if (param.startsWith("sslCertEnv")) sslCertEnv = value == null ? null : (String) value;
        else if (param.startsWith("triggerValues")) triggerValues = value == null ? null : (java.util.List<String>) value;
        else if (param.startsWith("urlIsHttps")) urlIsHttps = value == null ? true : (Boolean) value;
        com.openjiuwen.core.common.security.SslUtils.getSslConfig(verifySwitchEnv, sslCertEnv, triggerValues, urlIsHttps);
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "verifySwitchEnv", "\"abc\"", "sslCertEnv", "\"abc\""),
            Arguments.of("P0002", "NF", "verifySwitchEnv", "null", "sslCertEnv", "\"abc\""),
            Arguments.of("P0003", "FN_O", "verifySwitchEnv", "\"abc\"", "sslCertEnv", "null"),
            Arguments.of("P0004", "NN", "verifySwitchEnv", "null", "sslCertEnv", "null"),
            Arguments.of("P0005", "FF", "verifySwitchEnv", "\"abc\"", "triggerValues", "[1元素]"),
            Arguments.of("P0006", "NF", "verifySwitchEnv", "null", "triggerValues", "[1元素]"),
            Arguments.of("P0007", "FN_O", "verifySwitchEnv", "\"abc\"", "triggerValues", "null"),
            Arguments.of("P0008", "NN", "verifySwitchEnv", "null", "triggerValues", "null"),
            Arguments.of("P0009", "FF", "verifySwitchEnv", "\"abc\"", "urlIsHttps", "true"),
            Arguments.of("P0010", "NF", "verifySwitchEnv", "null", "urlIsHttps", "true"),
            Arguments.of("P0011", "FN_O", "verifySwitchEnv", "\"abc\"", "urlIsHttps", "null"),
            Arguments.of("P0012", "NN", "verifySwitchEnv", "null", "urlIsHttps", "null"),
            Arguments.of("P0013", "FF", "sslCertEnv", "\"abc\"", "triggerValues", "[1元素]"),
            Arguments.of("P0014", "NF_O", "sslCertEnv", "null", "triggerValues", "[1元素]"),
            Arguments.of("P0015", "FN_O", "sslCertEnv", "\"abc\"", "triggerValues", "null"),
            Arguments.of("P0016", "NN_O", "sslCertEnv", "null", "triggerValues", "null"),
            Arguments.of("P0017", "FF", "sslCertEnv", "\"abc\"", "urlIsHttps", "true"),
            Arguments.of("P0018", "NF_O", "sslCertEnv", "null", "urlIsHttps", "true"),
            Arguments.of("P0019", "FN_O", "sslCertEnv", "\"abc\"", "urlIsHttps", "null"),
            Arguments.of("P0020", "NN_O", "sslCertEnv", "null", "urlIsHttps", "null"),
            Arguments.of("P0021", "FF", "triggerValues", "[1元素]", "urlIsHttps", "true"),
            Arguments.of("P0022", "NF_O", "triggerValues", "null", "urlIsHttps", "true"),
            Arguments.of("P0023", "FN_O", "triggerValues", "[1元素]", "urlIsHttps", "null"),
            Arguments.of("P0024", "NN_O", "triggerValues", "null", "urlIsHttps", "null")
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
        // 真实接线：getSslConfig(verifySwitchEnv, sslCertEnv, triggerValues, urlIsHttps) 不抛异常，真正传 value。
        String verifySwitchEnv = "verify"; String sslCertEnv = "cert"; java.util.List<String> triggerValues = java.util.List.of("off"); boolean urlIsHttps = true;
        if (is("verifySwitchEnv")) verifySwitchEnv = val("verifySwitchEnv") == null ? null : (String) val("verifySwitchEnv");
        if (is("sslCertEnv")) sslCertEnv = val("sslCertEnv") == null ? null : (String) val("sslCertEnv");
        if (is("triggerValues")) triggerValues = val("triggerValues") == null ? null : (java.util.List<String>) val("triggerValues");
        if (is("urlIsHttps")) urlIsHttps = val("urlIsHttps") == null ? true : (Boolean) val("urlIsHttps");
        com.openjiuwen.core.common.security.SslUtils.getSslConfig(verifySwitchEnv, sslCertEnv, triggerValues, urlIsHttps);
    }
}
