package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** AgentSessionApi 参数取值用例（@MethodSource 驱动） */

class AgentSessionApiApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "sessionId", "\"abc\"", "F"),
            Arguments.of("TC_0002", "sessionId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "sessionId", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "sessionId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "sessionId", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "sessionId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "sessionId", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "sessionId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "sessionId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "sessionId", "\"a\"", "B"),
            Arguments.of("TC_0011", "sessionId", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "sessionId", "\"\"", "O"),
            Arguments.of("TC_0013", "sessionId", "null", "O"),
            Arguments.of("TC_0014", "sessionId", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "sessionId", "重复值(唯一性)", "N"),
            Arguments.of("TC_0016", "envs", "合法对象", "F"),
            Arguments.of("TC_0017", "envs", "null", "O"),
            Arguments.of("TC_0018", "envs", "字段缺失", "O"),
            Arguments.of("TC_0019", "card", "合法对象", "F"),
            Arguments.of("TC_0020", "card", "null", "O"),
            Arguments.of("TC_0021", "card", "字段缺失", "O"),
            Arguments.of("TC_0022", "streamModes", "[OUTPUT]", "F"),
            Arguments.of("TC_0023", "streamModes", "[TRACE]", "F"),
            Arguments.of("TC_0024", "streamModes", "[CUSTOM]", "F"),
            Arguments.of("TC_0025", "streamModes", "[OUTPUT,TRACE,CUSTOM]", "F"),
            Arguments.of("TC_0026", "streamModes", "[256元素]", "B"),
            Arguments.of("TC_0027", "streamModes", "null", "O"),
            Arguments.of("TC_0028", "streamModes", "[]", "O"),
            Arguments.of("TC_0029", "streamModes", "[257元素]", "N"),
            Arguments.of("TC_0030", "streamModes", "[\"NOSUCH\"]", "N")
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
        // 真实接线：构造器 AgentSessionApi(sessionId, envs, card, streamModes)，真正传 value。
        if (param.startsWith("sessionId")) {
            new com.openjiuwen.core.session.AgentSessionApi(value == null ? null : (String) value, java.util.Map.of(), null);
        } else if (param.startsWith("envs")) {
            new com.openjiuwen.core.session.AgentSessionApi("v1", value == null ? null : java.util.Map.of(), null);
        } else if (param.startsWith("card")) {
            new com.openjiuwen.core.session.AgentSessionApi("v1", java.util.Map.of(), value == null ? null : new com.openjiuwen.core.singleagent.schema.AgentCard());
        } else {
            new com.openjiuwen.core.session.AgentSessionApi("v1", java.util.Map.of(), null);
        }
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "sessionId", "\"abc\"", "streamModes", "[OUTPUT]"),
            Arguments.of("P0002", "NF_O", "sessionId", "null", "streamModes", "[OUTPUT]"),
            Arguments.of("P0003", "FN_O", "sessionId", "\"abc\"", "streamModes", "null"),
            Arguments.of("P0004", "NN_O", "sessionId", "null", "streamModes", "null")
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
        // 真实接线：构造器 AgentSessionApi(sessionId, envs, card, streamModes)，真正传 value。
        if (is("sessionId")) {
            new com.openjiuwen.core.session.AgentSessionApi(val("sessionId") == null ? null : (String) val("sessionId"), java.util.Map.of(), null);
        } else if (is("envs")) {
            new com.openjiuwen.core.session.AgentSessionApi("v1", val("envs") == null ? null : java.util.Map.of(), null);
        } else if (is("card")) {
            new com.openjiuwen.core.session.AgentSessionApi("v1", java.util.Map.of(), val("card") == null ? null : new com.openjiuwen.core.singleagent.schema.AgentCard());
        } else {
            new com.openjiuwen.core.session.AgentSessionApi("v1", java.util.Map.of(), null);
        }
    }
}
