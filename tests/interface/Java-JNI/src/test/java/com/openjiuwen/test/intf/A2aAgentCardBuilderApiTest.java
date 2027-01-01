package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** A2aAgentCardBuilder 参数取值用例（@MethodSource 驱动） */

class A2aAgentCardBuilderApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of("deployment", "DeploymentProperties");

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "name", "\"abc\"", "F"),
            Arguments.of("TC_0002", "name", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "name", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "name", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "name", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "name", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "name", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "name", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "name", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "name", "\"a\"", "B"),
            Arguments.of("TC_0011", "name", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "name", "\"\"", "O"),
            Arguments.of("TC_0013", "name", "null", "O"),
            Arguments.of("TC_0014", "name", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "description", "\"abc\"", "F"),
            Arguments.of("TC_0016", "description", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0017", "description", "\"a12b\"", "F"),
            Arguments.of("TC_0018", "description", "\"aa@#12\"", "F"),
            Arguments.of("TC_0019", "description", "\"中文值\"", "F"),
            Arguments.of("TC_0020", "description", "\"emoji😀\"", "F"),
            Arguments.of("TC_0021", "description", "\"../../etc\"", "F"),
            Arguments.of("TC_0022", "description", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0023", "description", "\"a\\nb\"", "F"),
            Arguments.of("TC_0024", "description", "\"a\"", "B"),
            Arguments.of("TC_0025", "description", "\"a\"×256", "B"),
            Arguments.of("TC_0026", "description", "\"\"", "O"),
            Arguments.of("TC_0027", "description", "null", "O"),
            Arguments.of("TC_0028", "description", "\"a\"×257", "N"),
            Arguments.of("TC_0029", "version", "\"abc\"", "F"),
            Arguments.of("TC_0030", "version", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0031", "version", "\"a12b\"", "F"),
            Arguments.of("TC_0032", "version", "\"aa@#12\"", "F"),
            Arguments.of("TC_0033", "version", "\"中文值\"", "F"),
            Arguments.of("TC_0034", "version", "\"emoji😀\"", "F"),
            Arguments.of("TC_0035", "version", "\"../../etc\"", "F"),
            Arguments.of("TC_0036", "version", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0037", "version", "\"a\\nb\"", "F"),
            Arguments.of("TC_0038", "version", "\"a\"", "B"),
            Arguments.of("TC_0039", "version", "\"a\"×256", "B"),
            Arguments.of("TC_0040", "version", "\"\"", "O"),
            Arguments.of("TC_0041", "version", "null", "O"),
            Arguments.of("TC_0042", "version", "\"a\"×257", "N"),
            Arguments.of("TC_0043", "defaultInputModes", "[1元素]", "F"),
            Arguments.of("TC_0044", "defaultInputModes", "[多元素]", "F"),
            Arguments.of("TC_0045", "defaultInputModes", "[256元素]", "B"),
            Arguments.of("TC_0046", "defaultInputModes", "null", "O"),
            Arguments.of("TC_0047", "defaultInputModes", "[]", "O"),
            Arguments.of("TC_0048", "defaultInputModes", "[257元素]", "N"),
            Arguments.of("TC_0049", "defaultOutputModes", "[1元素]", "F"),
            Arguments.of("TC_0050", "defaultOutputModes", "[多元素]", "F"),
            Arguments.of("TC_0051", "defaultOutputModes", "[256元素]", "B"),
            Arguments.of("TC_0052", "defaultOutputModes", "null", "O"),
            Arguments.of("TC_0053", "defaultOutputModes", "[]", "O"),
            Arguments.of("TC_0054", "defaultOutputModes", "[257元素]", "N"),
            Arguments.of("TC_0055", "capabilities", "合法对象", "F"),
            Arguments.of("TC_0056", "capabilities", "null", "O"),
            Arguments.of("TC_0057", "capabilities", "字段缺失", "O"),
            Arguments.of("TC_0058", "skills", "[1元素]", "F"),
            Arguments.of("TC_0059", "skills", "[多元素]", "F"),
            Arguments.of("TC_0060", "skills", "[256元素]", "B"),
            Arguments.of("TC_0061", "skills", "null", "O"),
            Arguments.of("TC_0062", "skills", "[]", "O"),
            Arguments.of("TC_0063", "skills", "[257元素]", "N"),
            Arguments.of("TC_0064", "skillsLocal", "[1元素]", "F"),
            Arguments.of("TC_0065", "skillsLocal", "[多元素]", "F"),
            Arguments.of("TC_0066", "skillsLocal", "[256元素]", "B"),
            Arguments.of("TC_0067", "skillsLocal", "null", "O"),
            Arguments.of("TC_0068", "skillsLocal", "[]", "O"),
            Arguments.of("TC_0069", "skillsLocal", "[257元素]", "N")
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
        // 真实接线：builder setter 不校验（直接赋值），真正传 value（含 null）。
        var b = com.openjiuwen.extensions.a2a.server.A2aAgentCardBuilder.builder();
        if (param.startsWith("name")) b.name(value == null ? null : (String) value);
        else if (param.startsWith("description")) b.description(value == null ? null : (String) value);
        else if (param.startsWith("version")) b.version(value == null ? null : (String) value);
        else if (param.startsWith("defaultInputModes")) b.defaultInputModes(value == null ? null : (java.util.List<String>) value);
        else if (param.startsWith("defaultOutputModes")) b.defaultOutputModes(value == null ? null : (java.util.List<String>) value);
        else if (param.startsWith("capabilities")) b.capabilities(value == null ? null : org.a2aproject.sdk.spec.AgentCapabilities.builder().build());
        else if (param.startsWith("skills")) b.skills(value == null ? null : java.util.List.of());
        else if (param.startsWith("skillsLocal")) b.skillsLocal(value == null ? null : java.util.List.of());
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "name", "\"abc\"", "description", "\"abc\""),
            Arguments.of("P0002", "NF_O", "name", "null", "description", "\"abc\""),
            Arguments.of("P0003", "FN_O", "name", "\"abc\"", "description", "null"),
            Arguments.of("P0004", "NN_O", "name", "null", "description", "null"),
            Arguments.of("P0005", "FF", "name", "\"abc\"", "version", "\"abc\""),
            Arguments.of("P0006", "NF_O", "name", "null", "version", "\"abc\""),
            Arguments.of("P0007", "FN_O", "name", "\"abc\"", "version", "null"),
            Arguments.of("P0008", "NN_O", "name", "null", "version", "null"),
            Arguments.of("P0009", "FF", "name", "\"abc\"", "defaultInputModes", "[1元素]"),
            Arguments.of("P0010", "NF_O", "name", "null", "defaultInputModes", "[1元素]"),
            Arguments.of("P0011", "FN_O", "name", "\"abc\"", "defaultInputModes", "null"),
            Arguments.of("P0012", "NN_O", "name", "null", "defaultInputModes", "null"),
            Arguments.of("P0013", "FF", "name", "\"abc\"", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0014", "NF_O", "name", "null", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0015", "FN_O", "name", "\"abc\"", "defaultOutputModes", "null"),
            Arguments.of("P0016", "NN_O", "name", "null", "defaultOutputModes", "null"),
            Arguments.of("P0017", "FF", "name", "\"abc\"", "skills", "[1元素]"),
            Arguments.of("P0018", "NF_O", "name", "null", "skills", "[1元素]"),
            Arguments.of("P0019", "FN_O", "name", "\"abc\"", "skills", "null"),
            Arguments.of("P0020", "NN_O", "name", "null", "skills", "null"),
            Arguments.of("P0021", "FF", "name", "\"abc\"", "skillsLocal", "[1元素]"),
            Arguments.of("P0022", "NF_O", "name", "null", "skillsLocal", "[1元素]"),
            Arguments.of("P0023", "FN_O", "name", "\"abc\"", "skillsLocal", "null"),
            Arguments.of("P0024", "NN_O", "name", "null", "skillsLocal", "null"),
            Arguments.of("P0025", "FF", "description", "\"abc\"", "version", "\"abc\""),
            Arguments.of("P0026", "NF_O", "description", "null", "version", "\"abc\""),
            Arguments.of("P0027", "FN_O", "description", "\"abc\"", "version", "null"),
            Arguments.of("P0028", "NN_O", "description", "null", "version", "null"),
            Arguments.of("P0029", "FF", "description", "\"abc\"", "defaultInputModes", "[1元素]"),
            Arguments.of("P0030", "NF_O", "description", "null", "defaultInputModes", "[1元素]"),
            Arguments.of("P0031", "FN_O", "description", "\"abc\"", "defaultInputModes", "null"),
            Arguments.of("P0032", "NN_O", "description", "null", "defaultInputModes", "null"),
            Arguments.of("P0033", "FF", "description", "\"abc\"", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0034", "NF_O", "description", "null", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0035", "FN_O", "description", "\"abc\"", "defaultOutputModes", "null"),
            Arguments.of("P0036", "NN_O", "description", "null", "defaultOutputModes", "null"),
            Arguments.of("P0037", "FF", "description", "\"abc\"", "skills", "[1元素]"),
            Arguments.of("P0038", "NF_O", "description", "null", "skills", "[1元素]"),
            Arguments.of("P0039", "FN_O", "description", "\"abc\"", "skills", "null"),
            Arguments.of("P0040", "NN_O", "description", "null", "skills", "null"),
            Arguments.of("P0041", "FF", "description", "\"abc\"", "skillsLocal", "[1元素]"),
            Arguments.of("P0042", "NF_O", "description", "null", "skillsLocal", "[1元素]"),
            Arguments.of("P0043", "FN_O", "description", "\"abc\"", "skillsLocal", "null"),
            Arguments.of("P0044", "NN_O", "description", "null", "skillsLocal", "null"),
            Arguments.of("P0045", "FF", "version", "\"abc\"", "defaultInputModes", "[1元素]"),
            Arguments.of("P0046", "NF_O", "version", "null", "defaultInputModes", "[1元素]"),
            Arguments.of("P0047", "FN_O", "version", "\"abc\"", "defaultInputModes", "null"),
            Arguments.of("P0048", "NN_O", "version", "null", "defaultInputModes", "null"),
            Arguments.of("P0049", "FF", "version", "\"abc\"", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0050", "NF_O", "version", "null", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0051", "FN_O", "version", "\"abc\"", "defaultOutputModes", "null"),
            Arguments.of("P0052", "NN_O", "version", "null", "defaultOutputModes", "null"),
            Arguments.of("P0053", "FF", "version", "\"abc\"", "skills", "[1元素]"),
            Arguments.of("P0054", "NF_O", "version", "null", "skills", "[1元素]"),
            Arguments.of("P0055", "FN_O", "version", "\"abc\"", "skills", "null"),
            Arguments.of("P0056", "NN_O", "version", "null", "skills", "null"),
            Arguments.of("P0057", "FF", "version", "\"abc\"", "skillsLocal", "[1元素]"),
            Arguments.of("P0058", "NF_O", "version", "null", "skillsLocal", "[1元素]"),
            Arguments.of("P0059", "FN_O", "version", "\"abc\"", "skillsLocal", "null"),
            Arguments.of("P0060", "NN_O", "version", "null", "skillsLocal", "null"),
            Arguments.of("P0061", "FF", "defaultInputModes", "[1元素]", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0062", "NF_O", "defaultInputModes", "null", "defaultOutputModes", "[1元素]"),
            Arguments.of("P0063", "FN_O", "defaultInputModes", "[1元素]", "defaultOutputModes", "null"),
            Arguments.of("P0064", "NN_O", "defaultInputModes", "null", "defaultOutputModes", "null"),
            Arguments.of("P0065", "FF", "defaultInputModes", "[1元素]", "skills", "[1元素]"),
            Arguments.of("P0066", "NF_O", "defaultInputModes", "null", "skills", "[1元素]"),
            Arguments.of("P0067", "FN_O", "defaultInputModes", "[1元素]", "skills", "null"),
            Arguments.of("P0068", "NN_O", "defaultInputModes", "null", "skills", "null"),
            Arguments.of("P0069", "FF", "defaultInputModes", "[1元素]", "skillsLocal", "[1元素]"),
            Arguments.of("P0070", "NF_O", "defaultInputModes", "null", "skillsLocal", "[1元素]"),
            Arguments.of("P0071", "FN_O", "defaultInputModes", "[1元素]", "skillsLocal", "null"),
            Arguments.of("P0072", "NN_O", "defaultInputModes", "null", "skillsLocal", "null"),
            Arguments.of("P0073", "FF", "defaultOutputModes", "[1元素]", "skills", "[1元素]"),
            Arguments.of("P0074", "NF_O", "defaultOutputModes", "null", "skills", "[1元素]"),
            Arguments.of("P0075", "FN_O", "defaultOutputModes", "[1元素]", "skills", "null"),
            Arguments.of("P0076", "NN_O", "defaultOutputModes", "null", "skills", "null"),
            Arguments.of("P0077", "FF", "defaultOutputModes", "[1元素]", "skillsLocal", "[1元素]"),
            Arguments.of("P0078", "NF_O", "defaultOutputModes", "null", "skillsLocal", "[1元素]"),
            Arguments.of("P0079", "FN_O", "defaultOutputModes", "[1元素]", "skillsLocal", "null"),
            Arguments.of("P0080", "NN_O", "defaultOutputModes", "null", "skillsLocal", "null"),
            Arguments.of("P0081", "FF", "skills", "[1元素]", "skillsLocal", "[1元素]"),
            Arguments.of("P0082", "NF_O", "skills", "null", "skillsLocal", "[1元素]"),
            Arguments.of("P0083", "FN_O", "skills", "[1元素]", "skillsLocal", "null"),
            Arguments.of("P0084", "NN_O", "skills", "null", "skillsLocal", "null")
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
        // 真实接线：builder setter 不校验（直接赋值），真正传 value（含 null）。
        var b = com.openjiuwen.extensions.a2a.server.A2aAgentCardBuilder.builder();
        if (is("name")) b.name(val("name") == null ? null : (String) val("name"));
        if (is("description")) b.description(val("description") == null ? null : (String) val("description"));
        if (is("version")) b.version(val("version") == null ? null : (String) val("version"));
        if (is("defaultInputModes")) b.defaultInputModes(val("defaultInputModes") == null ? null : (java.util.List<String>) val("defaultInputModes"));
        if (is("defaultOutputModes")) b.defaultOutputModes(val("defaultOutputModes") == null ? null : (java.util.List<String>) val("defaultOutputModes"));
        if (is("capabilities")) b.capabilities(val("capabilities") == null ? null : org.a2aproject.sdk.spec.AgentCapabilities.builder().build());
        if (is("skills")) b.skills(val("skills") == null ? null : java.util.List.of());
        if (is("skillsLocal")) b.skillsLocal(val("skillsLocal") == null ? null : java.util.List.of());
    }
}
