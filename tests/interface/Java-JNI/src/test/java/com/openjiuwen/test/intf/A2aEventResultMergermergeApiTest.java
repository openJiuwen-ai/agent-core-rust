package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** A2aEventResultMerger.merge 参数取值用例（@MethodSource 驱动） */

class A2aEventResultMergermergeApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "events", "[1元素]", "F"),
            Arguments.of("TC_0002", "events", "[多元素]", "F"),
            Arguments.of("TC_0003", "events", "[256元素]", "B"),
            Arguments.of("TC_0004", "events", "null", "O"),
            Arguments.of("TC_0005", "events", "[]", "O"),
            Arguments.of("TC_0006", "events", "[257元素]", "N")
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
        // 接线：A2aEventResultMerger.merge(events)
        java.util.List<java.util.Map<String,Object>> events = new java.util.ArrayList<>();
        if (value instanceof java.util.List) {
            for (Object ignored : (java.util.List<?>) value) events.add(new java.util.HashMap<>());
        }
        com.openjiuwen.extensions.a2a.client.merge.A2aEventResultMerger.merge(events);
    }

}
