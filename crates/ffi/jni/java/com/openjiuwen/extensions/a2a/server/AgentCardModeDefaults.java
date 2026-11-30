/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import java.util.List;

/** Agent Card 默认输入、输出媒体类型的不可变快照。 */
final class AgentCardModeDefaults {

    private static final List<String> STANDARD_MODES =
            List.of("text/plain", "application/json");

    private final List<String> inputModes;
    private final List<String> outputModes;

    private AgentCardModeDefaults(List<String> inputModes, List<String> outputModes) {
        this.inputModes = inputModes;
        this.outputModes = outputModes;
    }

    static AgentCardModeDefaults standard() {
        return new AgentCardModeDefaults(STANDARD_MODES, STANDARD_MODES);
    }

    AgentCardModeDefaults withInputModes(List<String> modes) {
        return new AgentCardModeDefaults(modes, outputModes);
    }

    AgentCardModeDefaults withOutputModes(List<String> modes) {
        return new AgentCardModeDefaults(inputModes, modes);
    }

    List<String> inputModes() {
        return inputModes;
    }

    List<String> outputModes() {
        return outputModes;
    }
}
