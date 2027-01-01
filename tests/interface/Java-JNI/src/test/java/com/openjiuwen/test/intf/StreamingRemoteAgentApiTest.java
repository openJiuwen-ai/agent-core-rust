package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** StreamingRemoteAgent 参数取值用例（@MethodSource 驱动） */

class StreamingRemoteAgentApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "agentId", "\"abc\"", "F"),
            Arguments.of("TC_0002", "agentId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "agentId", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "agentId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "agentId", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "agentId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "agentId", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "agentId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "agentId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "agentId", "\"a\"", "B"),
            Arguments.of("TC_0011", "agentId", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "agentId", "\"\"", "O"),
            Arguments.of("TC_0013", "agentId", "null", "O"),
            Arguments.of("TC_0014", "agentId", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "agentId", "重复值(唯一性)", "N"),
            Arguments.of("TC_0016", "version", "\"abc\"", "F"),
            Arguments.of("TC_0017", "version", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0018", "version", "\"a12b\"", "F"),
            Arguments.of("TC_0019", "version", "\"aa@#12\"", "F"),
            Arguments.of("TC_0020", "version", "\"中文值\"", "F"),
            Arguments.of("TC_0021", "version", "\"emoji😀\"", "F"),
            Arguments.of("TC_0022", "version", "\"../../etc\"", "F"),
            Arguments.of("TC_0023", "version", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0024", "version", "\"a\\nb\"", "F"),
            Arguments.of("TC_0025", "version", "\"a\"", "B"),
            Arguments.of("TC_0026", "version", "\"a\"×256", "B"),
            Arguments.of("TC_0027", "version", "\"\"", "O"),
            Arguments.of("TC_0028", "version", "null", "O"),
            Arguments.of("TC_0029", "version", "\"a\"×257", "N"),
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
            Arguments.of("TC_0044", "topic", "\"abc\"", "F"),
            Arguments.of("TC_0045", "topic", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0046", "topic", "\"a12b\"", "F"),
            Arguments.of("TC_0047", "topic", "\"aa@#12\"", "F"),
            Arguments.of("TC_0048", "topic", "\"中文值\"", "F"),
            Arguments.of("TC_0049", "topic", "\"emoji😀\"", "F"),
            Arguments.of("TC_0050", "topic", "\"../../etc\"", "F"),
            Arguments.of("TC_0051", "topic", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0052", "topic", "\"a\\nb\"", "F"),
            Arguments.of("TC_0053", "topic", "\"a\"", "B"),
            Arguments.of("TC_0054", "topic", "\"a\"×256", "B"),
            Arguments.of("TC_0055", "topic", "\"\"", "O"),
            Arguments.of("TC_0056", "topic", "null", "O"),
            Arguments.of("TC_0057", "topic", "\"a\"×257", "N"),
            Arguments.of("TC_0058", "protocol", "MQ", "F"),
            Arguments.of("TC_0059", "protocol", "A2A", "F"),
            Arguments.of("TC_0060", "protocol", "null", "O"),
            Arguments.of("TC_0061", "protocol", "\"NOSUCH\"", "N"),
            Arguments.of("TC_0062", "config", "合法对象", "F"),
            Arguments.of("TC_0063", "config", "null", "O"),
            Arguments.of("TC_0064", "config", "字段缺失", "O")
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
        // 真实接线：构造器 StreamingRemoteAgent(agentId, version, description, topic, protocol, config)，
        // 每个参数真正传 value（null 也传），暴露构造器对 null/空/超长的容错（缺校验）。
        String agentId = "v1"; String version = "v"; String description = "d"; String topic = "t";
        com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum protocol =
            com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum.MQ;
        java.util.Map<String,Object> config = java.util.Map.of();
        if (param.startsWith("agentId")) agentId = value == null ? null : (String) value;
        else if (param.startsWith("version")) version = value == null ? null : (String) value;
        else if (param.startsWith("description")) description = value == null ? null : (String) value;
        else if (param.startsWith("topic")) topic = value == null ? null : (String) value;
        else if (param.startsWith("protocol")) protocol = value == null ? null : com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum.valueOf((String) value);
        else if (param.startsWith("config")) config = value == null ? null : java.util.Map.of();
        new com.openjiuwen.core.runner.drunner.remoteclient.StreamingRemoteAgent(agentId, version, description, topic, protocol, config);
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "agentId", "\"abc\"", "version", "\"abc\""),
            Arguments.of("P0002", "NF_O", "agentId", "null", "version", "\"abc\""),
            Arguments.of("P0003", "FN_O", "agentId", "\"abc\"", "version", "null"),
            Arguments.of("P0004", "NN_O", "agentId", "null", "version", "null"),
            Arguments.of("P0005", "FF", "agentId", "\"abc\"", "description", "\"abc\""),
            Arguments.of("P0006", "NF_O", "agentId", "null", "description", "\"abc\""),
            Arguments.of("P0007", "FN_O", "agentId", "\"abc\"", "description", "null"),
            Arguments.of("P0008", "NN_O", "agentId", "null", "description", "null"),
            Arguments.of("P0009", "FF", "agentId", "\"abc\"", "topic", "\"abc\""),
            Arguments.of("P0010", "NF_O", "agentId", "null", "topic", "\"abc\""),
            Arguments.of("P0011", "FN_O", "agentId", "\"abc\"", "topic", "null"),
            Arguments.of("P0012", "NN_O", "agentId", "null", "topic", "null"),
            Arguments.of("P0013", "FF", "agentId", "\"abc\"", "protocol", "MQ"),
            Arguments.of("P0014", "NF_O", "agentId", "null", "protocol", "MQ"),
            Arguments.of("P0015", "FN_O", "agentId", "\"abc\"", "protocol", "null"),
            Arguments.of("P0016", "NN_O", "agentId", "null", "protocol", "null"),
            Arguments.of("P0017", "FF", "version", "\"abc\"", "description", "\"abc\""),
            Arguments.of("P0018", "NF_O", "version", "null", "description", "\"abc\""),
            Arguments.of("P0019", "FN_O", "version", "\"abc\"", "description", "null"),
            Arguments.of("P0020", "NN_O", "version", "null", "description", "null"),
            Arguments.of("P0021", "FF", "version", "\"abc\"", "topic", "\"abc\""),
            Arguments.of("P0022", "NF_O", "version", "null", "topic", "\"abc\""),
            Arguments.of("P0023", "FN_O", "version", "\"abc\"", "topic", "null"),
            Arguments.of("P0024", "NN_O", "version", "null", "topic", "null"),
            Arguments.of("P0025", "FF", "version", "\"abc\"", "protocol", "MQ"),
            Arguments.of("P0026", "NF_O", "version", "null", "protocol", "MQ"),
            Arguments.of("P0027", "FN_O", "version", "\"abc\"", "protocol", "null"),
            Arguments.of("P0028", "NN_O", "version", "null", "protocol", "null"),
            Arguments.of("P0029", "FF", "description", "\"abc\"", "topic", "\"abc\""),
            Arguments.of("P0030", "NF_O", "description", "null", "topic", "\"abc\""),
            Arguments.of("P0031", "FN_O", "description", "\"abc\"", "topic", "null"),
            Arguments.of("P0032", "NN_O", "description", "null", "topic", "null"),
            Arguments.of("P0033", "FF", "description", "\"abc\"", "protocol", "MQ"),
            Arguments.of("P0034", "NF_O", "description", "null", "protocol", "MQ"),
            Arguments.of("P0035", "FN_O", "description", "\"abc\"", "protocol", "null"),
            Arguments.of("P0036", "NN_O", "description", "null", "protocol", "null"),
            Arguments.of("P0037", "FF", "topic", "\"abc\"", "protocol", "MQ"),
            Arguments.of("P0038", "NF_O", "topic", "null", "protocol", "MQ"),
            Arguments.of("P0039", "FN_O", "topic", "\"abc\"", "protocol", "null"),
            Arguments.of("P0040", "NN_O", "topic", "null", "protocol", "null")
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
        // 真实接线：构造器 StreamingRemoteAgent(agentId, version, description, topic, protocol, config)，
        // 每个参数真正传 value（null 也传），暴露构造器对 null/空/超长的容错（缺校验）。
        String agentId = "v1"; String version = "v"; String description = "d"; String topic = "t";
        com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum protocol =
            com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum.MQ;
        java.util.Map<String,Object> config = java.util.Map.of();
        if (is("agentId")) agentId = val("agentId") == null ? null : (String) val("agentId");
        if (is("version")) version = val("version") == null ? null : (String) val("version");
        if (is("description")) description = val("description") == null ? null : (String) val("description");
        if (is("topic")) topic = val("topic") == null ? null : (String) val("topic");
        if (is("protocol")) protocol = val("protocol") == null ? null : com.openjiuwen.core.runner.drunner.remoteclient.ProtocolEnum.valueOf((String) val("protocol"));
        if (is("config")) config = val("config") == null ? null : java.util.Map.of();
        new com.openjiuwen.core.runner.drunner.remoteclient.StreamingRemoteAgent(agentId, version, description, topic, protocol, config);
    }
}
