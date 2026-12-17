package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** RedisStore 基础读写 参数取值用例（@MethodSource 驱动） */

class RedisStoreBasicApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "redisClient", "\"v\"字符串", "F"),
            Arguments.of("TC_0002", "redisClient", "数字123", "F"),
            Arguments.of("TC_0003", "redisClient", "Map对象", "F"),
            Arguments.of("TC_0004", "redisClient", "JSON对象", "F"),
            Arguments.of("TC_0005", "redisClient", "null", "N"),
            Arguments.of("TC_0006", "redisClient", "类型错(不兼容对象)", "N"),
            Arguments.of("TC_0007", "redisClient", "类型错(float)", "N"),
            Arguments.of("TC_0008", "redisClient", "类型错(bool)", "N"),
            Arguments.of("TC_0009", "redisClient", "类型错(array)", "N"),
            Arguments.of("TC_0010", "key", "\"abc\"", "F"),
            Arguments.of("TC_0011", "key", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0012", "key", "\"a12b\"", "F"),
            Arguments.of("TC_0013", "key", "\"aa@#12\"", "F"),
            Arguments.of("TC_0014", "key", "\"中文值\"", "F"),
            Arguments.of("TC_0015", "key", "\"emoji😀\"", "F"),
            Arguments.of("TC_0016", "key", "\"../../etc\"", "F"),
            Arguments.of("TC_0017", "key", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0018", "key", "\"a\\nb\"", "F"),
            Arguments.of("TC_0019", "key", "\"a\"", "B"),
            Arguments.of("TC_0020", "key", "\"a\"×256", "B"),
            Arguments.of("TC_0021", "key", "\"\"", "O"),
            Arguments.of("TC_0022", "key", "null", "O"),
            Arguments.of("TC_0023", "key", "\"a\"×257", "N"),
            Arguments.of("TC_0024", "value", "\"v\"字符串", "F"),
            Arguments.of("TC_0025", "value", "数字123", "F"),
            Arguments.of("TC_0026", "value", "Map对象", "F"),
            Arguments.of("TC_0027", "value", "JSON对象", "F"),
            Arguments.of("TC_0028", "value", "null", "O"),
            Arguments.of("TC_0029", "value", "类型错(不兼容对象)", "N"),
            Arguments.of("TC_0030", "value", "类型错(float)", "N"),
            Arguments.of("TC_0031", "value", "类型错(bool)", "N"),
            Arguments.of("TC_0032", "value", "类型错(array)", "N"),
            Arguments.of("TC_0033", "expiry", "-100", "F"),
            Arguments.of("TC_0034", "expiry", "0", "F"),
            Arguments.of("TC_0035", "expiry", "99", "F"),
            Arguments.of("TC_0036", "expiry", "-2147483648", "B"),
            Arguments.of("TC_0037", "expiry", "2147483647", "B")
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
        // 无参构造走 Rust 进程内存储，无需真实 Redis
        if (param.startsWith("redisClient")) {
            new com.openjiuwen.extensions.store.kv.RedisStore(value);  // null → requireNonNull NPE
        } else {
            var store = new com.openjiuwen.extensions.store.kv.RedisStore();
            if (param.startsWith("key") && value instanceof String) store.get((String) value);
            else if (param.startsWith("value")) store.set("k", value);
            else if (param.startsWith("expiry") && value instanceof Number) store.exclusiveSet("k", "v", ((Number) value).intValue());
        }
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "redisClient", "\"v\"字符串", "key", "\"abc\""),
            Arguments.of("P0002", "NF", "redisClient", "null", "key", "\"abc\""),
            Arguments.of("P0003", "FN_O", "redisClient", "\"v\"字符串", "key", "null"),
            Arguments.of("P0004", "NN", "redisClient", "null", "key", "null"),
            Arguments.of("P0005", "FF", "redisClient", "\"v\"字符串", "value", "\"v\"字符串"),
            Arguments.of("P0006", "NF", "redisClient", "null", "value", "\"v\"字符串"),
            Arguments.of("P0007", "FN_O", "redisClient", "\"v\"字符串", "value", "null"),
            Arguments.of("P0008", "NN", "redisClient", "null", "value", "null"),
            Arguments.of("P0009", "FF", "redisClient", "\"v\"字符串", "expiry", "-100"),
            Arguments.of("P0010", "NF", "redisClient", "null", "expiry", "-100"),
            Arguments.of("P0011", "FF", "key", "\"abc\"", "value", "\"v\"字符串"),
            Arguments.of("P0012", "NF_O", "key", "null", "value", "\"v\"字符串"),
            Arguments.of("P0013", "FN_O", "key", "\"abc\"", "value", "null"),
            Arguments.of("P0014", "NN_O", "key", "null", "value", "null"),
            Arguments.of("P0015", "FF", "key", "\"abc\"", "expiry", "-100"),
            Arguments.of("P0016", "NF_O", "key", "null", "expiry", "-100"),
            Arguments.of("P0017", "FF", "value", "\"v\"字符串", "expiry", "-100"),
            Arguments.of("P0018", "NF_O", "value", "null", "expiry", "-100")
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
        // 无参构造走 Rust 进程内存储，无需真实 Redis
        if (is("redisClient")) {
            new com.openjiuwen.extensions.store.kv.RedisStore(val("redisClient"));  // null → requireNonNull NPE
        } else {
            var store = new com.openjiuwen.extensions.store.kv.RedisStore();
            if (is("key") && val("key") instanceof String) store.get((String) val("key"));
            if (is("value")) store.set("k", val("value"));
            if (is("expiry") && val("expiry") instanceof Number) store.exclusiveSet("k", "v", ((Number) val("expiry")).intValue());
        }
    }
}
