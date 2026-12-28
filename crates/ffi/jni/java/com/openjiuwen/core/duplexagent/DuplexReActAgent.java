package com.openjiuwen.core.duplexagent;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerAccess;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.jni.JniDuplexReActAgent;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/** 通过 Rust 会话引擎执行文本及语音轮次。先关闭绑定的运行时，再关闭智能体。 */
public final class DuplexReActAgent extends BaseAgent implements AutoCloseable {
    private static final ObjectMapper MAPPER = new ObjectMapper();
    private final Controller controller = new Controller();
    private final DuplexControllerConfig config = new DuplexControllerConfig();
    private final JniDuplexReActAgent agent;
    private final AbilityManager abilities;
    private final boolean sessionCheckpoint;

    public DuplexReActAgent(AgentCard card, ReactRuntimeConfig runtime) {
        super(Objects.requireNonNull(card, "card"));
        Objects.requireNonNull(runtime, "runtime");
        if (card.getId() == null || card.getId().isBlank()
                || (runtime.getAgentId() != null && !runtime.getAgentId().equals(card.getId()))) {
            throw new IllegalArgumentException("A matching, non-blank agent ID is required");
        }
        sessionCheckpoint = runtime.isSessionCheckpointEnabled();
        Map<String, Object> options = Map.of(
                "react_config", BridgeMappers.SNAKE.convertValue(runtime.getReactConfig(), Map.class),
                "system_prompt", runtime.getSystemPrompt(),
                "enable_session_checkpoint", sessionCheckpoint,
                "llm_streaming", runtime.isLlmStreaming());
        agent = new JniDuplexReActAgent(card.getId(), card.getName(),
                Objects.requireNonNullElse(card.getDescription(), ""), encode(options));
        abilities = new DuplexAbilityManager(agent);
        // 轮次在原生会话中执行，Java 只提供卡片、配置和能力的查询入口。
        ControllerAccess.initParallelComponents(new ControllerAccess.ParallelComponents(
                controller, card, config, abilities, null, null, null, null));
    }

    String handle() {
        return agent.handle();
    }

    /** 查看当前配置和能力。原生轮次不创建 Java 任务调度器，使用轮次运行时取消。 */
    public Controller getController() {
        return controller;
    }

    /** 启用检查点时仅清除本智能体的双工历史。默认模式沿用 Runner 的会话释放行为。 */
    public void releaseSession(String sessionId) {
        if (sessionId == null || sessionId.isBlank()) {
            throw new IllegalArgumentException("sessionId is required");
        }
        agent.releaseSession(sessionId);
        if (!sessionCheckpoint) {
            Runner.release(sessionId);
        }
    }

    @Override
    public AbilityManager getAbilityManager() {
        return abilities;
    }

    @Override
    public BaseAgent configure(Object value) {
        if (value instanceof DuplexControllerConfig) {
            return this;
        }
        if (value instanceof Map<?, ?> options && options.size() == 1
                && Boolean.TRUE.equals(options.get("enableSessionUaAtomicity"))) {
            return this;
        }
        throw new IllegalArgumentException("Duplex sessions require enableSessionUaAtomicity=true");
    }

    @Override
    public Object getConfig() {
        return config;
    }

    @Override
    public Object invoke(Object inputs, Session session) {
        return readResult(agent.invoke(request(inputs, session), session.getSessionId()));
    }

    @Override
    public Iterator<Object> stream(Object inputs, Session session, List<StreamMode> modes) {
        Object frames = readResult(agent.stream(request(inputs, session), session.getSessionId()));
        if (frames instanceof List<?> list) {
            return list.stream().map(Object.class::cast).iterator();
        }
        throw new IllegalStateException("Invalid duplex stream response");
    }

    private String request(Object inputs, Session session) {
        agent.handle();
        Objects.requireNonNull(session, "session");
        Map<String, Object> body = new LinkedHashMap<>();
        if (inputs instanceof Map<?, ?> map) {
            map.forEach((key, value) -> body.put(String.valueOf(key), value));
        } else {
            body.put("query", Objects.toString(inputs, ""));
        }
        body.putIfAbsent("conversation_id", session.getSessionId());
        return encode(body);
    }

    static String encode(Object value) {
        try {
            return MAPPER.writeValueAsString(value);
        } catch (JsonProcessingException error) {
            throw new IllegalArgumentException("Invalid duplex input", error);
        }
    }

    static Object readResult(String json) {
        try {
            Object result = MAPPER.readValue(json, Object.class);
            if (result instanceof Map<?, ?> fields && ("error".equals(fields.get("result_type"))
                    || fields.containsKey("status") && fields.containsKey("code"))) {
                Object message = fields.get("message");
                throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg", String.valueOf(message == null ? fields.get("output") : message));
            }
            return result;
        } catch (JsonProcessingException error) {
            throw new IllegalStateException("Invalid duplex response", error);
        }
    }

    /** 关闭实例。已启用的双工检查点保留到显式释放会话为止。 */
    @Override
    public void close() {
        agent.close();
    }
}
