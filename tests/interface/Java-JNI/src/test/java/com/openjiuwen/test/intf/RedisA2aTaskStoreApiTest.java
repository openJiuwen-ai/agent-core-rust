package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** RedisA2aTaskStore 参数取值用例（@MethodSource 驱动） */

class RedisA2aTaskStoreApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "redisUrl", "\"abc\"", "F"),
            Arguments.of("TC_0002", "redisUrl", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "redisUrl", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "redisUrl", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "redisUrl", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "redisUrl", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "redisUrl", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "redisUrl", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "redisUrl", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "redisUrl", "\"a\"", "B"),
            Arguments.of("TC_0011", "redisUrl", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "redisUrl", "\"\"", "O"),
            Arguments.of("TC_0013", "redisUrl", "null", "O"),
            Arguments.of("TC_0014", "redisUrl", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "taskId", "\"abc\"", "F"),
            Arguments.of("TC_0016", "taskId", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0017", "taskId", "\"a12b\"", "F"),
            Arguments.of("TC_0018", "taskId", "\"aa@#12\"", "F"),
            Arguments.of("TC_0019", "taskId", "\"中文值\"", "F"),
            Arguments.of("TC_0020", "taskId", "\"emoji😀\"", "F"),
            Arguments.of("TC_0021", "taskId", "\"../../etc\"", "F"),
            Arguments.of("TC_0022", "taskId", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0023", "taskId", "\"a\\nb\"", "F"),
            Arguments.of("TC_0024", "taskId", "\"a\"", "B"),
            Arguments.of("TC_0025", "taskId", "\"a\"×256", "B"),
            Arguments.of("TC_0026", "taskId", "\"\"", "O"),
            Arguments.of("TC_0027", "taskId", "null", "O"),
            Arguments.of("TC_0028", "taskId", "\"a\"×257", "N"),
            Arguments.of("TC_0029", "taskId", "重复值(唯一性)", "N")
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
        // fromRedisUrl 建进程内 store；get/delete 走进程内
        if (param.startsWith("redisUrl") && value instanceof String) {
            com.openjiuwen.extensions.a2a.server.tasks.RedisA2aTaskStore.fromRedisUrl((String) value);
        } else if (param.startsWith("taskId") && value instanceof String) {
            com.openjiuwen.extensions.a2a.server.tasks.RedisA2aTaskStore.fromRedisUrl("redis://h:1").get((String) value);
        }
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "redisUrl", "\"abc\"", "taskId", "\"abc\""),
            Arguments.of("P0002", "NF_O", "redisUrl", "null", "taskId", "\"abc\""),
            Arguments.of("P0003", "FN_O", "redisUrl", "\"abc\"", "taskId", "null"),
            Arguments.of("P0004", "NN_O", "redisUrl", "null", "taskId", "null")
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
        // fromRedisUrl 建进程内 store；get/delete 走进程内
        if (is("redisUrl") && val("redisUrl") instanceof String) {
            com.openjiuwen.extensions.a2a.server.tasks.RedisA2aTaskStore.fromRedisUrl((String) val("redisUrl"));
        } else if (is("taskId") && val("taskId") instanceof String) {
            com.openjiuwen.extensions.a2a.server.tasks.RedisA2aTaskStore.fromRedisUrl("redis://h:1").get((String) val("taskId"));
        }
    }
}
