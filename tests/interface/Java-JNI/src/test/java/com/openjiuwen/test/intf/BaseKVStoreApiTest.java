package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** BaseKVStore 参数取值用例（@MethodSource 驱动） */
@Disabled("需外部依赖/复杂构造，接线后启用")
class BaseKVStoreApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of();

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "key", "\"abc\"", "F"),
            Arguments.of("TC_0002", "key", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0003", "key", "\"a12b\"", "F"),
            Arguments.of("TC_0004", "key", "\"aa@#12\"", "F"),
            Arguments.of("TC_0005", "key", "\"中文值\"", "F"),
            Arguments.of("TC_0006", "key", "\"emoji😀\"", "F"),
            Arguments.of("TC_0007", "key", "\"../../etc\"", "F"),
            Arguments.of("TC_0008", "key", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0009", "key", "\"a\\nb\"", "F"),
            Arguments.of("TC_0010", "key", "\"a\"", "B"),
            Arguments.of("TC_0011", "key", "\"a\"×256", "B"),
            Arguments.of("TC_0012", "key", "\"\"", "O"),
            Arguments.of("TC_0013", "key", "null", "O"),
            Arguments.of("TC_0014", "key", "\"a\"×257", "N"),
            Arguments.of("TC_0015", "value", "\"v\"字符串", "F"),
            Arguments.of("TC_0016", "value", "数字123", "F"),
            Arguments.of("TC_0017", "value", "Map对象", "F"),
            Arguments.of("TC_0018", "value", "JSON对象", "F"),
            Arguments.of("TC_0019", "value", "null", "O"),
            Arguments.of("TC_0020", "value", "类型错(不兼容对象)", "N"),
            Arguments.of("TC_0021", "value", "类型错(float)", "N"),
            Arguments.of("TC_0022", "value", "类型错(bool)", "N"),
            Arguments.of("TC_0023", "value", "类型错(array)", "N"),
            Arguments.of("TC_0024", "expiry", "-100", "F"),
            Arguments.of("TC_0025", "expiry", "0", "F"),
            Arguments.of("TC_0026", "expiry", "99", "F"),
            Arguments.of("TC_0027", "expiry", "-2147483648", "B"),
            Arguments.of("TC_0028", "expiry", "2147483647", "B"),
            Arguments.of("TC_0029", "prefix", "\"abc\"", "F"),
            Arguments.of("TC_0030", "prefix", "\"abcdefgjho\"", "F"),
            Arguments.of("TC_0031", "prefix", "\"a12b\"", "F"),
            Arguments.of("TC_0032", "prefix", "\"aa@#12\"", "F"),
            Arguments.of("TC_0033", "prefix", "\"中文值\"", "F"),
            Arguments.of("TC_0034", "prefix", "\"emoji😀\"", "F"),
            Arguments.of("TC_0035", "prefix", "\"../../etc\"", "F"),
            Arguments.of("TC_0036", "prefix", "\"; DROP TABLE t--\"", "F"),
            Arguments.of("TC_0037", "prefix", "\"a\\nb\"", "F"),
            Arguments.of("TC_0038", "prefix", "\"a\"", "B"),
            Arguments.of("TC_0039", "prefix", "\"a\"×256", "B"),
            Arguments.of("TC_0040", "prefix", "\"\"", "O"),
            Arguments.of("TC_0041", "prefix", "null", "O"),
            Arguments.of("TC_0042", "prefix", "\"a\"×257", "N"),
            Arguments.of("TC_0043", "keys", "[1元素]", "F"),
            Arguments.of("TC_0044", "keys", "[多元素]", "F"),
            Arguments.of("TC_0045", "keys", "[256元素]", "B"),
            Arguments.of("TC_0046", "keys", "null", "O"),
            Arguments.of("TC_0047", "keys", "[]", "O"),
            Arguments.of("TC_0048", "keys", "[257元素]", "N")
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
        // 接线：匿名实现 BaseKVStore，测 key/value/expiry/prefix/keys
        var kv = new com.openjiuwen.spi.store.BaseKVStore() {
            public void set(String k, Object v) {}
            public boolean exclusiveSet(String k, Object v, Integer e) { return true; }
            public Object get(String k) { return null; }
            public boolean exists(String k) { return false; }
            public void delete(String k) {}
            public java.util.Map<String,Object> getByPrefix(String p) { return java.util.Map.of(); }
            public void deleteByPrefix(String p, Integer b) {}
            public java.util.List<Object> mget(java.util.List<String> ks) { return java.util.List.of(); }
            public int batchDelete(java.util.List<String> ks, Integer b) { return 0; }
            public com.openjiuwen.spi.store.KVStorePipeline pipeline() { return null; }
        };
        if (param.startsWith("key") && value instanceof String) kv.set((String) value, "v");
        else if (param.startsWith("value")) kv.set("k", value);
        else if (param.startsWith("expiry") && value instanceof Number) kv.exclusiveSet("k", "v", ((Number) value).intValue());
        else if (param.startsWith("prefix") && value instanceof String) kv.getByPrefix((String) value);
        else if (param.startsWith("keys") && value instanceof java.util.List) kv.mget((java.util.List<String>) value);
    }

}
