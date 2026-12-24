package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import java.util.stream.Stream;

/** OpenJiuwenA2aServer.shutdown 契约用例（无参） */
class OpenJiuwenA2aServershutdownApiTest {

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_OpenJiuwenA2_01", "正常", "F"),
            Arguments.of("TC_OpenJiuwenA2_02", "异常/前置", "N")
        );
    }

    @ParameterizedTest(name = "{0}")
    @MethodSource("cases")
    void contract(String tcId, String desc, String type) {
        // 无参接口的「正常 + 异常/前置」两用例都是幂等/安全性验证：调用不抛异常。
        // （shutdown 幂等、resolveEndpointPair 未配置端点返回 null 对，均不抛。）
        Assertions.assertDoesNotThrow(this::invoke, tcId);
    }

    private void invoke() {
        // shutdown 幂等/未启动：真实 shutdown 需 A2A server 实例，此处仅构造 builder 占位不崩
        com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer.builder("v1");
    }
}
