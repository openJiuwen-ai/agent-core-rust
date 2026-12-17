package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** LocalFunction 参数取值用例（@MethodSource 驱动） */

class LocalFunctionApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of("card", "ToolCard");

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "card", "合法对象", "F"),
            Arguments.of("TC_0002", "card", "null", "N"),
            Arguments.of("TC_0003", "card.id", "\"abc\"", "F"),
            Arguments.of("TC_0004", "card.id", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0005", "card.id", "\"a12b\"", "F"),
            Arguments.of("TC_0006", "card.id", "\"aa@#12\"", "F"),
            Arguments.of("TC_0007", "card.id", "\"中文值\"", "F"),
            Arguments.of("TC_0008", "card.id", "\"emoji😀\"", "F"),
            Arguments.of("TC_0009", "card.id", "\"../../etc\"", "F"),
            Arguments.of("TC_0010", "card.id", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0011", "card.id", "\"a\\nb\"", "F"),
            Arguments.of("TC_0012", "card.id", "\"a\"", "B"),
            Arguments.of("TC_0013", "card.id", "\"a\"×256", "B"),
            Arguments.of("TC_0014", "card.id", "\"\"", "N"),
            Arguments.of("TC_0015", "card.id", "null", "N"),
            Arguments.of("TC_0016", "card.id", "\"a\"×257", "N"),
            Arguments.of("TC_0017", "card.id", "重复值(唯一性)", "N"),
            Arguments.of("TC_0018", "card.name", "\"abc\"", "F"),
            Arguments.of("TC_0019", "card.name", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0020", "card.name", "\"a12b\"", "F"),
            Arguments.of("TC_0021", "card.name", "\"aa@#12\"", "F"),
            Arguments.of("TC_0022", "card.name", "\"中文值\"", "F"),
            Arguments.of("TC_0023", "card.name", "\"emoji😀\"", "F"),
            Arguments.of("TC_0024", "card.name", "\"../../etc\"", "F"),
            Arguments.of("TC_0025", "card.name", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0026", "card.name", "\"a\\nb\"", "F"),
            Arguments.of("TC_0027", "card.name", "\"a\"", "B"),
            Arguments.of("TC_0028", "card.name", "\"a\"×256", "B"),
            Arguments.of("TC_0029", "card.name", "\"\"", "O"),
            Arguments.of("TC_0030", "card.name", "null", "O"),
            Arguments.of("TC_0031", "card.name", "\"a\"×257", "N"),
            Arguments.of("TC_0032", "card.description", "\"abc\"", "F"),
            Arguments.of("TC_0033", "card.description", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0034", "card.description", "\"a12b\"", "F"),
            Arguments.of("TC_0035", "card.description", "\"aa@#12\"", "F"),
            Arguments.of("TC_0036", "card.description", "\"中文值\"", "F"),
            Arguments.of("TC_0037", "card.description", "\"emoji😀\"", "F"),
            Arguments.of("TC_0038", "card.description", "\"../../etc\"", "F"),
            Arguments.of("TC_0039", "card.description", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0040", "card.description", "\"a\\nb\"", "F"),
            Arguments.of("TC_0041", "card.description", "\"a\"", "B"),
            Arguments.of("TC_0042", "card.description", "\"a\"×256", "B"),
            Arguments.of("TC_0043", "card.description", "\"\"", "O"),
            Arguments.of("TC_0044", "card.description", "null", "O"),
            Arguments.of("TC_0045", "card.description", "\"a\"×257", "N"),
            Arguments.of("TC_0046", "card.inputParams", "[1元素]", "F"),
            Arguments.of("TC_0047", "card.inputParams", "[多元素]", "F"),
            Arguments.of("TC_0048", "card.inputParams", "[256元素]", "B"),
            Arguments.of("TC_0049", "card.inputParams", "null", "O"),
            Arguments.of("TC_0050", "card.inputParams", "[]", "O"),
            Arguments.of("TC_0051", "card.inputParams", "[257元素]", "N"),
            Arguments.of("TC_0052", "card.properties", "[1元素]", "F"),
            Arguments.of("TC_0053", "card.properties", "[多元素]", "F"),
            Arguments.of("TC_0054", "card.properties", "[256元素]", "B"),
            Arguments.of("TC_0055", "card.properties", "null", "O"),
            Arguments.of("TC_0056", "card.properties", "[]", "O"),
            Arguments.of("TC_0057", "card.properties", "[257元素]", "N"),
            Arguments.of("TC_0058", "func", "合法回调", "F"),
            Arguments.of("TC_0059", "func", "null", "N")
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
        // 真实接线：构造器 LocalFunction(card, func) 校验 func null（→ IAE）、card（super），真正传 value。
        if (param.startsWith("card")) {
            com.openjiuwen.core.foundation.tool.ToolCard card = value instanceof com.openjiuwen.core.foundation.tool.ToolCard
                ? (com.openjiuwen.core.foundation.tool.ToolCard) value
                : (value == null ? null : com.openjiuwen.core.foundation.tool.ToolCard.builder().id("v1").name("n").build());
            new com.openjiuwen.core.foundation.tool.function.LocalFunction(card, (java.util.function.Function<java.util.Map<String,Object>,Object>) m -> m.get("k"));
        } else if (param.startsWith("func")) {
            new com.openjiuwen.core.foundation.tool.function.LocalFunction(com.openjiuwen.core.foundation.tool.ToolCard.builder().id("v1").name("n").build(), value == null ? null : (java.util.function.Function<java.util.Map<String,Object>,Object>) m -> m.get("k"));
        }
    }

}
