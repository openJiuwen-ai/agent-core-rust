package com.openjiuwen.testkit;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * 取值简写 → 真实可执行值 解析器。
 *
 * <p>测试用例里使用的取值简写（如 {@code "a"×256}、{@code [256元素]}、{@code -2147483649}、{@code 类型错(int)}
 * 等）不是可直接传入的门面实参，本类把它解析成真实 Java 值，供参数化测试的 invoke 使用。
 */
public final class TestValues {

    private TestValues() {}

    /** 把取值简写解析成真实值；无法识别的原样返回字符串。 */
    public static Object resolve(String v) {
        if (v == null) return null;
        switch (v) {
            case "null": return null;
            case "\"\"": return "";
            case "\"a\"": return "a";
            case "\"a\"×256": return repeat("a", 256);
            case "\"a\"×257": return repeat("a", 257);
            case "超长257": return repeat("x", 257);
            case "类型错(int)":
            case "类型错(不兼容对象)":
            case "数字123": return 123;
            case "类型错(float)": return 1.5;
            case "类型错(bool)": return Boolean.TRUE;
            case "类型错(array)": return List.of("a", 1);
            case "\"v\"字符串": return "v";
            case "Map对象": return new HashMap<>();
            case "JSON对象": return Map.of("a", 1);
            case "合法对象":
            case "合法回调": return "valid";
            case "字段缺失": return null;  // Java 强类型门面层，字段缺失 ≈ null
            case "重复值(唯一性)": return "dup";
            case "[1元素]": return list(1);
            case "[多元素]": return list(3);
            case "[256元素]": return list(256);
            case "[257元素]": return list(257);
            case "[]": return Collections.emptyList();
            case "[OUTPUT]": return List.of("OUTPUT");
            case "[TRACE]": return List.of("TRACE");
            case "[CUSTOM]": return List.of("CUSTOM");
            case "[OUTPUT,TRACE,CUSTOM]": return List.of("OUTPUT", "TRACE", "CUSTOM");
            case "[\"NOSUCH\"]": return List.of("NOSUCH");
            case "true": return Boolean.TRUE;
            case "false": return Boolean.FALSE;
            // 枚举名原样返回字符串，由 invoke 里 valueOf 解析
            case "LOCAL": case "SANDBOX": case "MQ": case "A2A":
            case "OUTPUT": case "TRACE": case "CUSTOM":
            case "SUBMITTED": case "WORKING": case "PAUSED": case "INPUT_REQUIRED":
            case "COMPLETED": case "CANCELED": case "FAILED": case "WAITING": case "UNKNOWN":
            case "\"NOSUCH\"": return v.startsWith("\"") ? v.substring(1, v.length() - 1) : v;
            default: break;
        }
        // 带引号的普通字符串 → 去引号
        if (v.length() >= 2 && v.startsWith("\"") && v.endsWith("\"")) {
            return v.substring(1, v.length() - 1);
        }
        // "c"×N 重复串
        if (v.matches("\".\"×\\d+")) {
            String c = v.substring(1, 2);
            int n = Integer.parseInt(v.substring(v.indexOf('×') + 1));
            return repeat(c, n);
        }
        // 整数（含 int 越界 → long）
        if (v.matches("-?\\d+")) {
            try {
                return Integer.parseInt(v);
            } catch (NumberFormatException e) {
                return Long.parseLong(v);
            }
        }
        return v;
    }

    private static String repeat(String s, int n) {
        return String.join("", Collections.nCopies(n, s));
    }

    private static List<Object> list(int n) {
        List<Object> l = new ArrayList<>(n);
        for (int i = 0; i < n; i++) l.add("e" + i);
        return l;
    }
}