package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** DuplexAgentTurnRuntime 参数取值用例（@MethodSource 驱动） */
@Disabled("需外部依赖/复杂构造，接线后启用")
class DuplexAgentTurnRuntimeApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "agent", "合法对象", "F"),
            Arguments.of("TC_0002", "agent", "null", "O"),
            Arguments.of("TC_0003", "agent", "字段缺失", "O"),
            Arguments.of("TC_0004", "sessionId", "\"abc\"", "F"),
            Arguments.of("TC_0005", "sessionId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0006", "sessionId", "\"a12b\"", "F"),
            Arguments.of("TC_0007", "sessionId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0008", "sessionId", "\"中文值\"", "F"),
            Arguments.of("TC_0009", "sessionId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0010", "sessionId", "\"../../etc\"", "F"),
            Arguments.of("TC_0011", "sessionId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0012", "sessionId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0013", "sessionId", "\"a\"", "B"),
            Arguments.of("TC_0014", "sessionId", "\"a\"×256", "B"),
            Arguments.of("TC_0015", "sessionId", "\"\"", "O"),
            Arguments.of("TC_0016", "sessionId", "null", "O"),
            Arguments.of("TC_0017", "sessionId", "\"a\"×257", "N"),
            Arguments.of("TC_0018", "sessionId", "重复值(唯一性)", "N"),
            Arguments.of("TC_0019", "messageJson", "\"{}\"", "F"),
            Arguments.of("TC_0020", "messageJson", "合法对象", "F"),
            Arguments.of("TC_0021", "messageJson", "\"\"", "O"),
            Arguments.of("TC_0022", "messageJson", "null", "O"),
            Arguments.of("TC_0023", "messageJson", "\"not-json\"", "N"),
            Arguments.of("TC_0024", "messageJson", "超长257", "N"),
            Arguments.of("TC_0025", "messageJson", "类型错(int)", "N"),
            Arguments.of("TC_0026", "turnId", "\"abc\"", "F"),
            Arguments.of("TC_0027", "turnId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0028", "turnId", "\"a12b\"", "F"),
            Arguments.of("TC_0029", "turnId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0030", "turnId", "\"中文值\"", "F"),
            Arguments.of("TC_0031", "turnId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0032", "turnId", "\"../../etc\"", "F"),
            Arguments.of("TC_0033", "turnId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0034", "turnId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0035", "turnId", "\"a\"", "B"),
            Arguments.of("TC_0036", "turnId", "\"a\"×256", "B"),
            Arguments.of("TC_0037", "turnId", "\"\"", "O"),
            Arguments.of("TC_0038", "turnId", "null", "O"),
            Arguments.of("TC_0039", "turnId", "\"a\"×257", "N"),
            Arguments.of("TC_0040", "turnId", "重复值(唯一性)", "N"),
            Arguments.of("TC_0041", "listener", "合法回调", "F"),
            Arguments.of("TC_0042", "listener", "null", "O")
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
        // 接线：attach(agent) 测 agent 校验
        if (param.startsWith("agent")) {
            com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime.attach(
                value == null ? null : new com.openjiuwen.core.duplexagent.DuplexReActAgent(new com.openjiuwen.core.singleagent.schema.AgentCard(), new com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig(null, "")));
        }
    }

}
