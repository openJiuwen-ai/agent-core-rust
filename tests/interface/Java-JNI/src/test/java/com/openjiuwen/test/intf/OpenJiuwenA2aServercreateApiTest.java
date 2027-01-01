package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** OpenJiuwenA2aServer.create 参数取值用例（@MethodSource 驱动） */
@Disabled("需外部依赖/复杂构造，接线后启用")
class OpenJiuwenA2aServercreateApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of("cardSpec", "CardSpec");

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
            Arguments.of("TC_0016", "handler", "合法对象", "F"),
            Arguments.of("TC_0017", "handler", "null", "O"),
            Arguments.of("TC_0018", "handler", "字段缺失", "O"),
            Arguments.of("TC_0019", "port", "-100", "F"),
            Arguments.of("TC_0020", "port", "0", "F"),
            Arguments.of("TC_0021", "port", "99", "F"),
            Arguments.of("TC_0022", "port", "-2147483648", "B"),
            Arguments.of("TC_0023", "port", "2147483647", "B"),
            Arguments.of("TC_0024", "address", "\"abc\"", "F"),
            Arguments.of("TC_0025", "address", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0026", "address", "\"a12b\"", "F"),
            Arguments.of("TC_0027", "address", "\"aa@#12\"", "F"),
            Arguments.of("TC_0028", "address", "\"中文值\"", "F"),
            Arguments.of("TC_0029", "address", "\"emoji😀\"", "F"),
            Arguments.of("TC_0030", "address", "\"../../etc\"", "F"),
            Arguments.of("TC_0031", "address", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0032", "address", "\"a\\nb\"", "F"),
            Arguments.of("TC_0033", "address", "\"a\"", "B"),
            Arguments.of("TC_0034", "address", "\"a\"×256", "B"),
            Arguments.of("TC_0035", "address", "\"\"", "O"),
            Arguments.of("TC_0036", "address", "null", "O"),
            Arguments.of("TC_0037", "address", "\"a\"×257", "N"),
            Arguments.of("TC_0038", "contextPath", "\"abc\"", "F"),
            Arguments.of("TC_0039", "contextPath", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0040", "contextPath", "\"a12b\"", "F"),
            Arguments.of("TC_0041", "contextPath", "\"aa@#12\"", "F"),
            Arguments.of("TC_0042", "contextPath", "\"中文值\"", "F"),
            Arguments.of("TC_0043", "contextPath", "\"emoji😀\"", "F"),
            Arguments.of("TC_0044", "contextPath", "\"../../etc\"", "F"),
            Arguments.of("TC_0045", "contextPath", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0046", "contextPath", "\"a\\nb\"", "F"),
            Arguments.of("TC_0047", "contextPath", "\"a\"", "B"),
            Arguments.of("TC_0048", "contextPath", "\"a\"×256", "B"),
            Arguments.of("TC_0049", "contextPath", "\"\"", "O"),
            Arguments.of("TC_0050", "contextPath", "null", "O"),
            Arguments.of("TC_0051", "contextPath", "\"a\"×257", "N"),
            Arguments.of("TC_0052", "cardSpec", "合法对象", "F"),
            Arguments.of("TC_0053", "cardSpec", "null", "O"),
            Arguments.of("TC_0054", "cardSpec.name", "\"abc\"", "F"),
            Arguments.of("TC_0055", "cardSpec.name", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0056", "cardSpec.name", "\"a12b\"", "F"),
            Arguments.of("TC_0057", "cardSpec.name", "\"aa@#12\"", "F"),
            Arguments.of("TC_0058", "cardSpec.name", "\"中文值\"", "F"),
            Arguments.of("TC_0059", "cardSpec.name", "\"emoji😀\"", "F"),
            Arguments.of("TC_0060", "cardSpec.name", "\"../../etc\"", "F"),
            Arguments.of("TC_0061", "cardSpec.name", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0062", "cardSpec.name", "\"a\\nb\"", "F"),
            Arguments.of("TC_0063", "cardSpec.name", "\"a\"", "B"),
            Arguments.of("TC_0064", "cardSpec.name", "\"a\"×256", "B"),
            Arguments.of("TC_0065", "cardSpec.name", "\"\"", "O"),
            Arguments.of("TC_0066", "cardSpec.name", "null", "O"),
            Arguments.of("TC_0067", "cardSpec.name", "\"a\"×257", "N"),
            Arguments.of("TC_0068", "cardSpec.description", "\"abc\"", "F"),
            Arguments.of("TC_0069", "cardSpec.description", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0070", "cardSpec.description", "\"a12b\"", "F"),
            Arguments.of("TC_0071", "cardSpec.description", "\"aa@#12\"", "F"),
            Arguments.of("TC_0072", "cardSpec.description", "\"中文值\"", "F"),
            Arguments.of("TC_0073", "cardSpec.description", "\"emoji😀\"", "F"),
            Arguments.of("TC_0074", "cardSpec.description", "\"../../etc\"", "F"),
            Arguments.of("TC_0075", "cardSpec.description", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0076", "cardSpec.description", "\"a\\nb\"", "F"),
            Arguments.of("TC_0077", "cardSpec.description", "\"a\"", "B"),
            Arguments.of("TC_0078", "cardSpec.description", "\"a\"×256", "B"),
            Arguments.of("TC_0079", "cardSpec.description", "\"\"", "O"),
            Arguments.of("TC_0080", "cardSpec.description", "null", "O"),
            Arguments.of("TC_0081", "cardSpec.description", "\"a\"×257", "N"),
            Arguments.of("TC_0082", "cardSpec.version", "\"abc\"", "F"),
            Arguments.of("TC_0083", "cardSpec.version", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0084", "cardSpec.version", "\"a12b\"", "F"),
            Arguments.of("TC_0085", "cardSpec.version", "\"aa@#12\"", "F"),
            Arguments.of("TC_0086", "cardSpec.version", "\"中文值\"", "F"),
            Arguments.of("TC_0087", "cardSpec.version", "\"emoji😀\"", "F"),
            Arguments.of("TC_0088", "cardSpec.version", "\"../../etc\"", "F"),
            Arguments.of("TC_0089", "cardSpec.version", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0090", "cardSpec.version", "\"a\\nb\"", "F"),
            Arguments.of("TC_0091", "cardSpec.version", "\"a\"", "B"),
            Arguments.of("TC_0092", "cardSpec.version", "\"a\"×256", "B"),
            Arguments.of("TC_0093", "cardSpec.version", "\"\"", "O"),
            Arguments.of("TC_0094", "cardSpec.version", "null", "O"),
            Arguments.of("TC_0095", "cardSpec.version", "\"a\"×257", "N"),
            Arguments.of("TC_0096", "cardSpec.defaultInputModes", "[1元素]", "F"),
            Arguments.of("TC_0097", "cardSpec.defaultInputModes", "[多元素]", "F"),
            Arguments.of("TC_0098", "cardSpec.defaultInputModes", "[256元素]", "B"),
            Arguments.of("TC_0099", "cardSpec.defaultInputModes", "null", "O"),
            Arguments.of("TC_0100", "cardSpec.defaultInputModes", "[]", "O"),
            Arguments.of("TC_0101", "cardSpec.defaultInputModes", "[257元素]", "N"),
            Arguments.of("TC_0102", "cardSpec.defaultOutputModes", "[1元素]", "F"),
            Arguments.of("TC_0103", "cardSpec.defaultOutputModes", "[多元素]", "F"),
            Arguments.of("TC_0104", "cardSpec.defaultOutputModes", "[256元素]", "B"),
            Arguments.of("TC_0105", "cardSpec.defaultOutputModes", "null", "O"),
            Arguments.of("TC_0106", "cardSpec.defaultOutputModes", "[]", "O"),
            Arguments.of("TC_0107", "cardSpec.defaultOutputModes", "[257元素]", "N"),
            Arguments.of("TC_0108", "cardSpec.capabilities", "合法对象", "F"),
            Arguments.of("TC_0109", "cardSpec.capabilities", "null", "O"),
            Arguments.of("TC_0110", "cardSpec.capabilities", "字段缺失", "O"),
            Arguments.of("TC_0111", "cardSpec.skills", "[1元素]", "F"),
            Arguments.of("TC_0112", "cardSpec.skills", "[多元素]", "F"),
            Arguments.of("TC_0113", "cardSpec.skills", "[256元素]", "B"),
            Arguments.of("TC_0114", "cardSpec.skills", "null", "O"),
            Arguments.of("TC_0115", "cardSpec.skills", "[]", "O"),
            Arguments.of("TC_0116", "cardSpec.skills", "[257元素]", "N"),
            Arguments.of("TC_0117", "taskStore", "合法对象", "F"),
            Arguments.of("TC_0118", "taskStore", "null", "O"),
            Arguments.of("TC_0119", "taskStore", "字段缺失", "O"),
            Arguments.of("TC_0120", "registries", "[1元素]", "F"),
            Arguments.of("TC_0121", "registries", "[多元素]", "F"),
            Arguments.of("TC_0122", "registries", "[256元素]", "B"),
            Arguments.of("TC_0123", "registries", "null", "O"),
            Arguments.of("TC_0124", "registries", "[]", "O"),
            Arguments.of("TC_0125", "registries", "[257元素]", "N")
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
        // 接线：测 agentId/handler 校验（F 会真起服务端，此处主要测 N）
        if (param.startsWith("agentId")) {
            com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer.create(
                value == null ? null : (String) value, 1, "localhost", "/a2a", null, null, java.util.List.of());
        }
    }

}
