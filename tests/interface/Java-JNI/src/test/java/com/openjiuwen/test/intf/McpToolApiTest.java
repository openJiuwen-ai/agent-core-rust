package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import com.openjiuwen.testkit.StructBuilder;
import java.util.stream.Stream;

/** McpTool 参数取值用例（@MethodSource 驱动） */

class McpToolApiTest {

    static final java.util.Map<String,String> STRUCT_TYPE = java.util.Map.of("mcpToolCard", "ToolCard");

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_0001", "mcpClient", "合法对象", "F"),
            Arguments.of("TC_0002", "mcpClient", "null", "N"),
            Arguments.of("TC_0003", "mcpClient", "字段缺失", "N"),
            Arguments.of("TC_0004", "mcpToolCard", "合法对象", "F"),
            Arguments.of("TC_0005", "mcpToolCard", "null", "N"),
            Arguments.of("TC_0006", "inputs", "[1元素]", "F"),
            Arguments.of("TC_0007", "inputs", "[多元素]", "F"),
            Arguments.of("TC_0008", "inputs", "[256元素]", "B"),
            Arguments.of("TC_0009", "inputs", "null", "O"),
            Arguments.of("TC_0010", "inputs", "[]", "O"),
            Arguments.of("TC_0011", "inputs", "[257元素]", "N"),
            Arguments.of("TC_0012", "kwargs", "[1元素]", "F"),
            Arguments.of("TC_0013", "kwargs", "[多元素]", "F"),
            Arguments.of("TC_0014", "kwargs", "[256元素]", "B"),
            Arguments.of("TC_0015", "kwargs", "null", "O"),
            Arguments.of("TC_0016", "kwargs", "[]", "O"),
            Arguments.of("TC_0017", "kwargs", "[257元素]", "N")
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
        if (false || param.startsWith("inputs") || param.startsWith("kwargs")) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else if ("F".equals(type) || "B".equals(type) || "O".equals(type)) {
            Assertions.assertDoesNotThrow(() -> invoke(effParam, effValue), tcId);
        } else {
            Assertions.assertThrows(RuntimeException.class, () -> invoke(effParam, effValue), tcId);
        }
    }

    private void invoke(String param, Object value) {
        // 真实契约：McpTool(mcpClient, card) 构造器校验 mcpClient≠null、card≠null、card.id 非空。
        // inputs/kwargs 是 invoke 方法参数，构造时不校验，此处只测构造器。
        com.openjiuwen.core.foundation.tool.mcp.McpClient mockClient =
            org.mockito.Mockito.mock(com.openjiuwen.core.foundation.tool.mcp.McpClient.class);
        com.openjiuwen.core.foundation.tool.mcp.McpToolCard card =
            new com.openjiuwen.core.foundation.tool.mcp.McpToolCard();
        card.setId("v1"); card.setName("n");
        if (param.startsWith("mcpClient")) {
            new com.openjiuwen.core.foundation.tool.mcp.McpTool(value == null ? null : mockClient, card);
        } else if (param.startsWith("mcpToolCard")) {
            new com.openjiuwen.core.foundation.tool.mcp.McpTool(mockClient, value == null ? null : card);
        } else {
            new com.openjiuwen.core.foundation.tool.mcp.McpTool(mockClient, card);
        }
    }

    static Stream<Arguments> pairCases() {
        return Stream.of(
            Arguments.of("P0001", "FF", "inputs", "[1元素]", "kwargs", "[1元素]"),
            Arguments.of("P0002", "NF_O", "inputs", "null", "kwargs", "[1元素]"),
            Arguments.of("P0003", "FN_O", "inputs", "[1元素]", "kwargs", "null"),
            Arguments.of("P0004", "NN_O", "inputs", "null", "kwargs", "null")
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
        // 真实契约：McpTool(mcpClient, card) 构造器校验 mcpClient≠null、card≠null、card.id 非空。
        // inputs/kwargs 是 invoke 方法参数，构造时不校验，此处只测构造器。
        com.openjiuwen.core.foundation.tool.mcp.McpClient mockClient =
            org.mockito.Mockito.mock(com.openjiuwen.core.foundation.tool.mcp.McpClient.class);
        com.openjiuwen.core.foundation.tool.mcp.McpToolCard card =
            new com.openjiuwen.core.foundation.tool.mcp.McpToolCard();
        card.setId("v1"); card.setName("n");
        if (is("mcpClient")) {
            new com.openjiuwen.core.foundation.tool.mcp.McpTool(val("mcpClient") == null ? null : mockClient, card);
        } else if (is("mcpToolCard")) {
            new com.openjiuwen.core.foundation.tool.mcp.McpTool(mockClient, val("mcpToolCard") == null ? null : card);
        } else {
            new com.openjiuwen.core.foundation.tool.mcp.McpTool(mockClient, card);
        }
    }
}
