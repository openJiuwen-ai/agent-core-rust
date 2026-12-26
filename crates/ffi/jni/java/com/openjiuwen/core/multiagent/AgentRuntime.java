package com.openjiuwen.core.multiagent;

import java.util.Locale;

/** 标准团队所使用的运行时。 */
public enum AgentRuntime {
    REACT;

    /** 解析线格式名称。 */
    public static AgentRuntime fromWire(String value) {
        if (value == null) {
            throw new IllegalStateException("fromWire() returned no value");
        }
        try {
            return valueOf(value.trim().toUpperCase(Locale.ROOT));
        } catch (IllegalArgumentException error) {
            throw new IllegalStateException("valueOf() returned no value");
        }
    }
}
