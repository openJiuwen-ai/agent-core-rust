package com.openjiuwen.test.intf;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;

import java.util.stream.Stream;

/** A2ARemoteClient.resolveEndpointPair 契约用例（无参） */
class A2ARemoteClientresolveEndpointPairApiTest {

    static Stream<Arguments> cases() {
        return Stream.of(
            Arguments.of("TC_A2ARemoteCli_01", "正常", "F"),
            Arguments.of("TC_A2ARemoteCli_02", "异常/前置", "N")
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
        // resolveEndpointPair：卡未配置端点 → 返回 {null,null}，不抛异常
        var c = new com.openjiuwen.extensions.a2a.client.A2ARemoteClient(
            com.openjiuwen.core.runner.drunner.remoteclient.RemoteClientConfig.builder()
                .kwargs(java.util.Map.of("card", new com.openjiuwen.core.singleagent.schema.AgentCard()))
                .build());
        c.resolveEndpointPair();
    }
}
