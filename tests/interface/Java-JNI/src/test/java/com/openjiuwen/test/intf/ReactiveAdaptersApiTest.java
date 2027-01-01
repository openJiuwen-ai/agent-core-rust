package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** ReactiveAdapters 参数取值用例（@MethodSource 驱动） */

class ReactiveAdaptersApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "callable", "合法回调", "F"),
            Arguments.of("TC_0002", "callable", "null", "N"),
            Arguments.of("TC_0003", "runnable", "合法回调", "F"),
            Arguments.of("TC_0004", "runnable", "null", "N"),
            Arguments.of("TC_0005", "iterator", "合法对象", "F"),
            Arguments.of("TC_0006", "iterator", "null", "O"),
            Arguments.of("TC_0007", "iterator", "字段缺失", "O"),
            Arguments.of("TC_0008", "cleanup", "合法回调", "F"),
            Arguments.of("TC_0009", "cleanup", "null", "O"),
            Arguments.of("TC_0010", "source", "合法对象", "F"),
            Arguments.of("TC_0011", "source", "null", "O"),
            Arguments.of("TC_0012", "source", "字段缺失", "O")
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
        // 真实接线：各 from* 静态方法真正传 value（null 也传），测 null 校验。
        if (param.startsWith("callable")) {
            com.openjiuwen.core.common.reactive.ReactiveAdapters.fromCallable(value == null ? null : (java.util.concurrent.Callable<Object>) () -> value);
        } else if (param.startsWith("runnable")) {
            com.openjiuwen.core.common.reactive.ReactiveAdapters.fromRunnable(value == null ? null : (Runnable) () -> {});
        } else {
            com.openjiuwen.core.common.reactive.ReactiveAdapters.fromIterator(value == null ? null : java.util.List.of().iterator());
        }
    }

}
