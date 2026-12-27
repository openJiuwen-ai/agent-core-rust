package com.openjiuwen.core.duplexagent.sessionloop;

/** 观察标识使用实例和代际消除同名会话重连后的歧义。 */
final class Values {
    private Values() {}

    record Identity(String tenant, String agent, String device, String session, long generation, String instance) {}
}
