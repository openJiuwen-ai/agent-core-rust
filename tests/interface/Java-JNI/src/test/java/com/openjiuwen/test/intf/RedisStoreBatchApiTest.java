package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** RedisStore 批量/前缀 参数取值用例（@MethodSource 驱动） */

class RedisStoreBatchApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "prefix", "\"abc\"", "F"),
            Arguments.of("TC_0002", "prefix", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "prefix", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "prefix", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "prefix", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "prefix", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "prefix", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "prefix", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "prefix", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "prefix", "\"a\"", "B"),
            Arguments.of("TC_0011", "prefix", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "prefix", "\"\"", "O"),
            Arguments.of("TC_0013", "prefix", "null", "O"),
            Arguments.of("TC_0014", "prefix", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "keys", "[1元素]", "F"),
            Arguments.of("TC_0016", "keys", "[多元素]", "F"),
            Arguments.of("TC_0017", "keys", "[256元素]", "B"),
            Arguments.of("TC_0018", "keys", "null", "O"),
            Arguments.of("TC_0019", "keys", "[]", "O"),
            Arguments.of("TC_0020", "keys", "[257元素]", "N"),
            Arguments.of("TC_0021", "batchSize", "-100", "F"),
            Arguments.of("TC_0022", "batchSize", "0", "F"),
            Arguments.of("TC_0023", "batchSize", "99", "F"),
            Arguments.of("TC_0024", "batchSize", "-2147483648", "B"),
            Arguments.of("TC_0025", "batchSize", "2147483647", "B")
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
        // 无参构造走 Rust 进程内存储
        var store = new com.openjiuwen.extensions.store.kv.RedisStore();
        if (param.startsWith("prefix") && value instanceof String) store.getByPrefix((String) value);
        else if (param.startsWith("keys") && value instanceof java.util.List) store.mget((java.util.List<String>) value);
        else if (param.startsWith("batchSize") && value instanceof Number) store.deleteByPrefix("k", ((Number) value).intValue());
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "prefix", "\"abc\"", "keys", "[1元素]"),
            Arguments.of("P0002", "NF_O", "prefix", "null", "keys", "[1元素]"),
            Arguments.of("P0003", "FN_O", "prefix", "\"abc\"", "keys", "null"),
            Arguments.of("P0004", "NN_O", "prefix", "null", "keys", "null"),
            Arguments.of("P0005", "FF", "prefix", "\"abc\"", "batchSize", "-100"),
            Arguments.of("P0006", "NF_O", "prefix", "null", "batchSize", "-100"),
            Arguments.of("P0007", "FF", "keys", "[1元素]", "batchSize", "-100"),
            Arguments.of("P0008", "NF_O", "keys", "null", "batchSize", "-100")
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
        // 无参构造走 Rust 进程内存储
        var store = new com.openjiuwen.extensions.store.kv.RedisStore();
        if (is("prefix") && val("prefix") instanceof String) store.getByPrefix((String) val("prefix"));
        if (is("keys") && val("keys") instanceof java.util.List) store.mget((java.util.List<String>) val("keys"));
        if (is("batchSize") && val("batchSize") instanceof Number) store.deleteByPrefix("k", ((Number) val("batchSize")).intValue());
    }
}
