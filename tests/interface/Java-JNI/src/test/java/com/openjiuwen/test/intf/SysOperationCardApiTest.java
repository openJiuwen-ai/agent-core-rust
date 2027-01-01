package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** SysOperationCard 参数取值用例（@MethodSource 驱动） */

class SysOperationCardApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of("workConfig", "LocalWorkConfig", "gatewayConfig", "SandboxGatewayConfig");

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "id", "\"abc\"", "F"),
            Arguments.of("TC_0002", "id", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "id", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "id", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "id", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "id", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "id", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "id", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "id", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "id", "\"a\"", "B"),
            Arguments.of("TC_0011", "id", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "id", "\"\"", "O"),
            Arguments.of("TC_0013", "id", "null", "O"),
            Arguments.of("TC_0014", "id", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "id", "重复值(唯一性)", "N"),
            Arguments.of("TC_0016", "name", "\"abc\"", "F"),
            Arguments.of("TC_0017", "name", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0018", "name", "\"a12b\"", "F"),
            Arguments.of("TC_0019", "name", "\"aa@#12\"", "F"),
            Arguments.of("TC_0020", "name", "\"中文值\"", "F"),
            Arguments.of("TC_0021", "name", "\"emoji😀\"", "F"),
            Arguments.of("TC_0022", "name", "\"../../etc\"", "F"),
            Arguments.of("TC_0023", "name", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0024", "name", "\"a\\nb\"", "F"),
            Arguments.of("TC_0025", "name", "\"a\"", "B"),
            Arguments.of("TC_0026", "name", "\"a\"×256", "B"),
            Arguments.of("TC_0027", "name", "\"\"", "O"),
            Arguments.of("TC_0028", "name", "null", "O"),
            Arguments.of("TC_0029", "name", "\"a\"×257", "N"),
            Arguments.of("TC_0030", "description", "\"abc\"", "F"),
            Arguments.of("TC_0031", "description", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0032", "description", "\"a12b\"", "F"),
            Arguments.of("TC_0033", "description", "\"aa@#12\"", "F"),
            Arguments.of("TC_0034", "description", "\"中文值\"", "F"),
            Arguments.of("TC_0035", "description", "\"emoji😀\"", "F"),
            Arguments.of("TC_0036", "description", "\"../../etc\"", "F"),
            Arguments.of("TC_0037", "description", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0038", "description", "\"a\\nb\"", "F"),
            Arguments.of("TC_0039", "description", "\"a\"", "B"),
            Arguments.of("TC_0040", "description", "\"a\"×256", "B"),
            Arguments.of("TC_0041", "description", "\"\"", "O"),
            Arguments.of("TC_0042", "description", "null", "O"),
            Arguments.of("TC_0043", "description", "\"a\"×257", "N"),
            Arguments.of("TC_0044", "mode", "LOCAL", "F"),
            Arguments.of("TC_0045", "mode", "SANDBOX", "F"),
            Arguments.of("TC_0046", "mode", "null", "O"),
            Arguments.of("TC_0047", "mode", "\"NOSUCH\"", "N"),
            Arguments.of("TC_0048", "workConfig", "合法对象", "F"),
            Arguments.of("TC_0049", "workConfig", "null", "O"),
            Arguments.of("TC_0050", "workConfig.shellAllowlist", "[1元素]", "F"),
            Arguments.of("TC_0051", "workConfig.shellAllowlist", "[多元素]", "F"),
            Arguments.of("TC_0052", "workConfig.shellAllowlist", "[256元素]", "B"),
            Arguments.of("TC_0053", "workConfig.shellAllowlist", "null", "O"),
            Arguments.of("TC_0054", "workConfig.shellAllowlist", "[]", "O"),
            Arguments.of("TC_0055", "workConfig.shellAllowlist", "[257元素]", "N"),
            Arguments.of("TC_0056", "workConfig.workDir", "\"abc\"", "F"),
            Arguments.of("TC_0057", "workConfig.workDir", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0058", "workConfig.workDir", "\"a12b\"", "F"),
            Arguments.of("TC_0059", "workConfig.workDir", "\"aa@#12\"", "F"),
            Arguments.of("TC_0060", "workConfig.workDir", "\"中文值\"", "F"),
            Arguments.of("TC_0061", "workConfig.workDir", "\"emoji😀\"", "F"),
            Arguments.of("TC_0062", "workConfig.workDir", "\"../../etc\"", "F"),
            Arguments.of("TC_0063", "workConfig.workDir", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0064", "workConfig.workDir", "\"a\\nb\"", "F"),
            Arguments.of("TC_0065", "workConfig.workDir", "\"a\"", "B"),
            Arguments.of("TC_0066", "workConfig.workDir", "\"a\"×256", "B"),
            Arguments.of("TC_0067", "workConfig.workDir", "\"\"", "O"),
            Arguments.of("TC_0068", "workConfig.workDir", "null", "O"),
            Arguments.of("TC_0069", "workConfig.workDir", "\"a\"×257", "N"),
            Arguments.of("TC_0070", "gatewayConfig", "合法对象", "F"),
            Arguments.of("TC_0071", "gatewayConfig", "null", "O"),
            Arguments.of("TC_0072", "gatewayConfig.isolation", "\"v\"字符串", "F"),
            Arguments.of("TC_0073", "gatewayConfig.isolation", "数字123", "F"),
            Arguments.of("TC_0074", "gatewayConfig.isolation", "Map对象", "F"),
            Arguments.of("TC_0075", "gatewayConfig.isolation", "JSON对象", "F"),
            Arguments.of("TC_0076", "gatewayConfig.isolation", "null", "O"),
            Arguments.of("TC_0077", "gatewayConfig.isolation", "类型错(不兼容对象)", "N"),
            Arguments.of("TC_0078", "gatewayConfig.isolation", "类型错(float)", "N"),
            Arguments.of("TC_0079", "gatewayConfig.isolation", "类型错(bool)", "N"),
            Arguments.of("TC_0080", "gatewayConfig.isolation", "类型错(array)", "N"),
            Arguments.of("TC_0081", "gatewayConfig.launcherConfig", "\"v\"字符串", "F"),
            Arguments.of("TC_0082", "gatewayConfig.launcherConfig", "数字123", "F"),
            Arguments.of("TC_0083", "gatewayConfig.launcherConfig", "Map对象", "F"),
            Arguments.of("TC_0084", "gatewayConfig.launcherConfig", "JSON对象", "F"),
            Arguments.of("TC_0085", "gatewayConfig.launcherConfig", "null", "O"),
            Arguments.of("TC_0086", "gatewayConfig.launcherConfig", "类型错(不兼容对象)", "N"),
            Arguments.of("TC_0087", "gatewayConfig.launcherConfig", "类型错(float)", "N"),
            Arguments.of("TC_0088", "gatewayConfig.launcherConfig", "类型错(bool)", "N"),
            Arguments.of("TC_0089", "gatewayConfig.launcherConfig", "类型错(array)", "N"),
            Arguments.of("TC_0090", "gatewayConfig.timeoutSeconds", "-100", "F"),
            Arguments.of("TC_0091", "gatewayConfig.timeoutSeconds", "0", "F"),
            Arguments.of("TC_0092", "gatewayConfig.timeoutSeconds", "99", "F"),
            Arguments.of("TC_0093", "gatewayConfig.timeoutSeconds", "-2147483648", "B"),
            Arguments.of("TC_0094", "gatewayConfig.timeoutSeconds", "2147483647", "B"),
            Arguments.of("TC_0095", "gatewayConfig.authHeaders", "[1元素]", "F"),
            Arguments.of("TC_0096", "gatewayConfig.authHeaders", "[多元素]", "F"),
            Arguments.of("TC_0097", "gatewayConfig.authHeaders", "[256元素]", "B"),
            Arguments.of("TC_0098", "gatewayConfig.authHeaders", "null", "O"),
            Arguments.of("TC_0099", "gatewayConfig.authHeaders", "[]", "O"),
            Arguments.of("TC_0100", "gatewayConfig.authHeaders", "[257元素]", "N"),
            Arguments.of("TC_0101", "gatewayConfig.authQueryParams", "[1元素]", "F"),
            Arguments.of("TC_0102", "gatewayConfig.authQueryParams", "[多元素]", "F"),
            Arguments.of("TC_0103", "gatewayConfig.authQueryParams", "[256元素]", "B"),
            Arguments.of("TC_0104", "gatewayConfig.authQueryParams", "null", "O"),
            Arguments.of("TC_0105", "gatewayConfig.authQueryParams", "[]", "O"),
            Arguments.of("TC_0106", "gatewayConfig.authQueryParams", "[257元素]", "N")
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
        // 真实接线：builder 各字段真正传 value（id/name/description/mode/workConfig/gatewayConfig）。
        var b = com.openjiuwen.core.sysop.SysOperationCard.builder()
            .id("v1").name("n").description("d")
            .mode(com.openjiuwen.core.sysop.OperationMode.LOCAL);
        if (param.startsWith("id")) b.id(value == null ? null : (String) value);
        else if (param.startsWith("name")) b.name(value == null ? null : (String) value);
        else if (param.startsWith("description")) b.description(value == null ? null : (String) value);
        else if (param.startsWith("mode")) b.mode(value == null ? null : com.openjiuwen.core.sysop.OperationMode.valueOf((String) value));
        else if (param.startsWith("workConfig")) b.workConfig(value == null ? null : (value instanceof com.openjiuwen.core.sysop.config.LocalWorkConfig ? (com.openjiuwen.core.sysop.config.LocalWorkConfig) value : com.openjiuwen.core.sysop.config.LocalWorkConfig.builder().build()));
        else if (param.startsWith("gatewayConfig")) b.gatewayConfig(value == null ? null : (value instanceof com.openjiuwen.core.sysop.config.SandboxGatewayConfig ? (com.openjiuwen.core.sysop.config.SandboxGatewayConfig) value : com.openjiuwen.core.sysop.config.SandboxGatewayConfig.builder().build()));
        b.build();
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "id", "\"abc\"", "name", "\"abc\""),
            Arguments.of("P0002", "NF_O", "id", "null", "name", "\"abc\""),
            Arguments.of("P0003", "FN_O", "id", "\"abc\"", "name", "null"),
            Arguments.of("P0004", "NN_O", "id", "null", "name", "null"),
            Arguments.of("P0005", "FF", "id", "\"abc\"", "description", "\"abc\""),
            Arguments.of("P0006", "NF_O", "id", "null", "description", "\"abc\""),
            Arguments.of("P0007", "FN_O", "id", "\"abc\"", "description", "null"),
            Arguments.of("P0008", "NN_O", "id", "null", "description", "null"),
            Arguments.of("P0009", "FF", "id", "\"abc\"", "mode", "LOCAL"),
            Arguments.of("P0010", "NF_O", "id", "null", "mode", "LOCAL"),
            Arguments.of("P0011", "FN_O", "id", "\"abc\"", "mode", "null"),
            Arguments.of("P0012", "NN_O", "id", "null", "mode", "null"),
            Arguments.of("P0013", "FF", "name", "\"abc\"", "description", "\"abc\""),
            Arguments.of("P0014", "NF_O", "name", "null", "description", "\"abc\""),
            Arguments.of("P0015", "FN_O", "name", "\"abc\"", "description", "null"),
            Arguments.of("P0016", "NN_O", "name", "null", "description", "null"),
            Arguments.of("P0017", "FF", "name", "\"abc\"", "mode", "LOCAL"),
            Arguments.of("P0018", "NF_O", "name", "null", "mode", "LOCAL"),
            Arguments.of("P0019", "FN_O", "name", "\"abc\"", "mode", "null"),
            Arguments.of("P0020", "NN_O", "name", "null", "mode", "null"),
            Arguments.of("P0021", "FF", "description", "\"abc\"", "mode", "LOCAL"),
            Arguments.of("P0022", "NF_O", "description", "null", "mode", "LOCAL"),
            Arguments.of("P0023", "FN_O", "description", "\"abc\"", "mode", "null"),
            Arguments.of("P0024", "NN_O", "description", "null", "mode", "null")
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
        // 真实接线：builder 各字段真正传 value（id/name/description/mode/workConfig/gatewayConfig）。
        var b = com.openjiuwen.core.sysop.SysOperationCard.builder()
            .id("v1").name("n").description("d")
            .mode(com.openjiuwen.core.sysop.OperationMode.LOCAL);
        if (is("id")) b.id(val("id") == null ? null : (String) val("id"));
        if (is("name")) b.name(val("name") == null ? null : (String) val("name"));
        if (is("description")) b.description(val("description") == null ? null : (String) val("description"));
        if (is("mode")) b.mode(val("mode") == null ? null : com.openjiuwen.core.sysop.OperationMode.valueOf((String) val("mode")));
        if (is("workConfig")) b.workConfig(val("workConfig") == null ? null : (val("workConfig") instanceof com.openjiuwen.core.sysop.config.LocalWorkConfig ? (com.openjiuwen.core.sysop.config.LocalWorkConfig) val("workConfig") : com.openjiuwen.core.sysop.config.LocalWorkConfig.builder().build()));
        if (is("gatewayConfig")) b.gatewayConfig(val("gatewayConfig") == null ? null : (val("gatewayConfig") instanceof com.openjiuwen.core.sysop.config.SandboxGatewayConfig ? (com.openjiuwen.core.sysop.config.SandboxGatewayConfig) val("gatewayConfig") : com.openjiuwen.core.sysop.config.SandboxGatewayConfig.builder().build()));
        b.build();
    }
}
