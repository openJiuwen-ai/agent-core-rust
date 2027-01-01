package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** SchemaUtils 参数取值用例（@MethodSource 驱动） */

class SchemaUtilsApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "data", "合法对象", "F"),
            Arguments.of("TC_0002", "data", "null", "N"),
            Arguments.of("TC_0003", "data", "字段缺失", "N"),
            Arguments.of("TC_0004", "schema", "合法对象", "F"),
            Arguments.of("TC_0005", "schema", "null", "N"),
            Arguments.of("TC_0006", "schema", "字段缺失", "N"),
            Arguments.of("TC_0007", "clazz", "合法对象", "F"),
            Arguments.of("TC_0008", "clazz", "null", "O"),
            Arguments.of("TC_0009", "clazz", "字段缺失", "O")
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
        // 真实接线：validateWithSchema(data, schema) 对 data null 抛 ValidationError；getSchemaDict(clazz) 对 null 返回 null。
        if (param.startsWith("data")) {
            com.openjiuwen.core.common.utils.SchemaUtils.validateWithSchema(value == null ? null : java.util.Map.of(), java.util.Map.of());
        } else if (param.startsWith("schema")) {
            com.openjiuwen.core.common.utils.SchemaUtils.validateWithSchema(java.util.Map.of(), value == null ? null : java.util.Map.of());
        } else {
            com.openjiuwen.core.common.utils.SchemaUtils.getSchemaDict(value == null ? null : java.util.Map.class);
        }
    }

}
