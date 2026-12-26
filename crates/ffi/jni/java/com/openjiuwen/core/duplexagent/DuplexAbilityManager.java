package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.jni.JniDuplexReActAgent;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** 工具执行体由 Runner 注册。这里只将卡片同步给模型和原生工具目录。 */
final class DuplexAbilityManager extends AbilityManager {
    private final JniDuplexReActAgent agent;

    DuplexAbilityManager(JniDuplexReActAgent agent) {
        this.agent = agent;
    }

    @Override
    public AddAbilityResult add(Object ability) {
        if (ability instanceof List<?> items) {
            for (Object item : items) {
                register(item);
            }
        } else {
            register(ability);
        }
        return super.add(ability);
    }

    private void register(Object ability) {
        if (!(ability instanceof ToolCard card)) {
            throw new IllegalArgumentException("Duplex agent requires a ToolCard");
        }
        Map<String, Object> schema = new LinkedHashMap<>();
        schema.put("name", card.getName());
        schema.put("id", card.getId());
        schema.put("description", card.getDescription());
        schema.put("input_params", card.getInputParams() == null ? Map.of() : card.getInputParams());
        DuplexReActAgent.readResult(agent.addTool(DuplexReActAgent.encode(schema)));
    }
}
