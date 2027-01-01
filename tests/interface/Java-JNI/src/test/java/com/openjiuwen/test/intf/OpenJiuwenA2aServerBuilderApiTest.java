package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** OpenJiuwenA2aServer.Builder 参数取值用例（@MethodSource 驱动） */
@Disabled("需外部依赖/复杂构造，接线后启用")
class OpenJiuwenA2aServerBuilderApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of("deploymentProperties", "DeploymentProperties");

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "handler", "\"abc\"", "F"),
            Arguments.of("TC_0002", "handler", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "handler", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "handler", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "handler", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "handler", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "handler", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "handler", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "handler", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "handler", "\"a\"", "B"),
            Arguments.of("TC_0011", "handler", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "handler", "\"\"", "O"),
            Arguments.of("TC_0013", "handler", "null", "O"),
            Arguments.of("TC_0014", "handler", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "handler", "重复值(唯一性)", "N"),
            Arguments.of("TC_0016", "deploymentProperties", "合法对象", "F"),
            Arguments.of("TC_0017", "deploymentProperties", "null", "O"),
            Arguments.of("TC_0018", "deploymentProperties.host", "\"abc\"", "F"),
            Arguments.of("TC_0019", "deploymentProperties.host", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0020", "deploymentProperties.host", "\"a12b\"", "F"),
            Arguments.of("TC_0021", "deploymentProperties.host", "\"aa@#12\"", "F"),
            Arguments.of("TC_0022", "deploymentProperties.host", "\"中文值\"", "F"),
            Arguments.of("TC_0023", "deploymentProperties.host", "\"emoji😀\"", "F"),
            Arguments.of("TC_0024", "deploymentProperties.host", "\"../../etc\"", "F"),
            Arguments.of("TC_0025", "deploymentProperties.host", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0026", "deploymentProperties.host", "\"a\\nb\"", "F"),
            Arguments.of("TC_0027", "deploymentProperties.host", "\"a\"", "B"),
            Arguments.of("TC_0028", "deploymentProperties.host", "\"a\"×256", "B"),
            Arguments.of("TC_0029", "deploymentProperties.host", "\"\"", "O"),
            Arguments.of("TC_0030", "deploymentProperties.host", "null", "O"),
            Arguments.of("TC_0031", "deploymentProperties.host", "\"a\"×257", "N"),
            Arguments.of("TC_0032", "deploymentProperties.port", "-100", "F"),
            Arguments.of("TC_0033", "deploymentProperties.port", "0", "F"),
            Arguments.of("TC_0034", "deploymentProperties.port", "99", "F"),
            Arguments.of("TC_0035", "deploymentProperties.port", "-2147483648", "B"),
            Arguments.of("TC_0036", "deploymentProperties.port", "2147483647", "B"),
            Arguments.of("TC_0037", "deploymentProperties.contextPath", "\"abc\"", "F"),
            Arguments.of("TC_0038", "deploymentProperties.contextPath", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0039", "deploymentProperties.contextPath", "\"a12b\"", "F"),
            Arguments.of("TC_0040", "deploymentProperties.contextPath", "\"aa@#12\"", "F"),
            Arguments.of("TC_0041", "deploymentProperties.contextPath", "\"中文值\"", "F"),
            Arguments.of("TC_0042", "deploymentProperties.contextPath", "\"emoji😀\"", "F"),
            Arguments.of("TC_0043", "deploymentProperties.contextPath", "\"../../etc\"", "F"),
            Arguments.of("TC_0044", "deploymentProperties.contextPath", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0045", "deploymentProperties.contextPath", "\"a\\nb\"", "F"),
            Arguments.of("TC_0046", "deploymentProperties.contextPath", "\"a\"", "B"),
            Arguments.of("TC_0047", "deploymentProperties.contextPath", "\"a\"×256", "B"),
            Arguments.of("TC_0048", "deploymentProperties.contextPath", "\"\"", "O"),
            Arguments.of("TC_0049", "deploymentProperties.contextPath", "null", "O"),
            Arguments.of("TC_0050", "deploymentProperties.contextPath", "\"a\"×257", "N"),
            Arguments.of("TC_0051", "deploymentProperties.secure", "true", "F"),
            Arguments.of("TC_0052", "deploymentProperties.secure", "false", "F"),
            Arguments.of("TC_0053", "cardBuilder", "合法对象", "F"),
            Arguments.of("TC_0054", "cardBuilder", "null", "O"),
            Arguments.of("TC_0055", "cardBuilder", "字段缺失", "O"),
            Arguments.of("TC_0056", "executor", "合法回调", "F"),
            Arguments.of("TC_0057", "executor", "null", "O"),
            Arguments.of("TC_0058", "transportProperties", "合法对象", "F"),
            Arguments.of("TC_0059", "transportProperties", "null", "O"),
            Arguments.of("TC_0060", "transportProperties", "字段缺失", "O"),
            Arguments.of("TC_0061", "agentRegistry", "合法对象", "F"),
            Arguments.of("TC_0062", "agentRegistry", "null", "O"),
            Arguments.of("TC_0063", "agentRegistry", "字段缺失", "O"),
            Arguments.of("TC_0064", "taskStore", "合法对象", "F"),
            Arguments.of("TC_0065", "taskStore", "null", "O"),
            Arguments.of("TC_0066", "taskStore", "字段缺失", "O")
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
        // 接线：测 builder(agentId) 校验
        if (value == null) {
            com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer.builder((String) null);
        }
    }

}
