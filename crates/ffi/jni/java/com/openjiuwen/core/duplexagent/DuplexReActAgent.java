package com.openjiuwen.core.duplexagent;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerAccess;
import com.openjiuwen.core.duplexagent.api.session.SessionApi;
import com.openjiuwen.core.duplexagent.sessionloop.SessionEngine;
import java.util.concurrent.CompletionStage;
import java.util.function.Function;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.checkpointer.Checkpointer;
import com.openjiuwen.jni.JniSession;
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
    /** 正式语音轮的静默拒识候选。命中后记录用户输入和静默答复，不触发工具或播报。 */
    public static SessionApi.Answer rejectVoice() {
        return new SessionApi.Answer("<silent/>", List.of(), true);
    }

    private static final ObjectMapper MAPPER = new ObjectMapper();
    private final Controller controller = new Controller();
    private final DuplexControllerConfig config = new DuplexControllerConfig();
    private final JniDuplexReActAgent agent;
    private final AbilityManager abilities;
    private volatile boolean sessionCheckpoint;
    private final SessionEngine.Local localSessions;
    // ANDROID_PROFILE_BEGIN:session
    private final SessionApi.Agent engine;
    private final String role;
    // ANDROID_PROFILE_END

    public DuplexReActAgent(AgentCard card, ReactRuntimeConfig runtime) {
        super(Objects.requireNonNull(card, "card"));
        Objects.requireNonNull(runtime, "runtime");
        if (card.getId() == null || card.getId().isBlank()
                || (runtime.getAgentId() != null && !runtime.getAgentId().equals(card.getId()))) {
            throw new IllegalArgumentException("A matching, non-blank agent ID is required");
        }
        // ANDROID_PROFILE_BEGIN:session
        engine = null;
        role = null;
        // ANDROID_PROFILE_END
        sessionCheckpoint = runtime.isSessionCheckpointEnabled();
        Map<String, Object> options = Map.of(
                "react_config", BridgeMappers.SNAKE.convertValue(runtime.getReactConfig(), Map.class),
                "system_prompt", runtime.getSystemPrompt(),
                "enable_session_checkpoint", sessionCheckpoint,
                "llm_streaming", runtime.isLlmStreaming());
        agent = new JniDuplexReActAgent(card.getId(), card.getName(),
                Objects.requireNonNullElse(card.getDescription(), ""), encode(options));
        localSessions = new SessionEngine.Local(agent.handle());
        abilities = new DuplexAbilityManager(agent);
        // 轮次在原生会话中执行，Java 只提供卡片、配置和能力的查询入口。
        ControllerAccess.initParallelComponents(new ControllerAccess.ParallelComponents(
                controller, card, config, abilities, null, null, null, null));
    }

    // ANDROID_PROFILE_BEGIN:session
    /** 绑定 SDK 的模型、工具、输出、存储和 DA 回复端口。由同一个 Rust 智能体持有会话。 */
    public static DuplexReActAgent forSessions(SessionApi.Definition definition, SessionApi.Bindings bindings) {
        return new DuplexReActAgent(definition, bindings);
    }

    private static AgentCard card(String id) {
        var card = new AgentCard();
        card.setId(id);
        card.setName(id);
        return card;
    }

    private DuplexReActAgent(SessionApi.Definition definition, SessionApi.Bindings bindings) {
        super(card(definition.agentId()));
        role = definition.role();
        localSessions = null;
        agent = null;
        sessionCheckpoint = false;
        abilities = new AbilityManager();
        engine = SessionEngine.start(definition, bindings);
    }

    private SessionApi.Agent sessions() {
        if (engine == null) throw new IllegalStateException("Expected forSessions bindings");
        return engine;
    }

    /** 更新下一次会话使用的定义，不能改变 SA 或 DA 身份。 */
    public CompletionStage<SessionApi.Receipt> reloadDefinition(SessionApi.Definition next) {
        if (!next.role().equals(role)) throw new IllegalArgumentException("Role change");
        return sessions().reloadDefinition(next);
    }

    /** 刷新指定租户和来源的工具能力。 */
    public CompletionStage<SessionApi.Receipt> refreshCapabilities(String tenant, String source) {
        return sessions().refreshCapabilities(tenant, source);
    }
    // ANDROID_PROFILE_END

    /** 使用本地已装配的模型和工具，不重复创建 Agent 或引擎。 */
    public DuplexReActAgent forSessions() {
        local().handle();
        return this;
    }

    /** 为模型及匹配器读取的用户行补充迟到的转写。返回 null 或空白沿用原文。 */
    @FunctionalInterface
    public interface UserText {
        /** 可从不同的工作线程并发调用，不得阻塞或重入当前会话。 */
        String resolve(SessionApi.Scope scope, SessionApi.Message user);
    }

    /**
     * 为本地实例启用历史恢复，不改变进程默认存储。首次打开会话后或关闭后不允许更换。
     * store 以作用域键保存 JSON 字符串，未命中返回 null。texts 不会改写已冻结或持久化的输入。
     * @throws IllegalStateException 已开始使用、已关闭或通过外部端口装配
     */
    public synchronized DuplexReActAgent withHistoryStore(Checkpointer store, UserText texts) {
        Objects.requireNonNull(store, "store");
        Objects.requireNonNull(texts, "texts");
        JniSession.historyStore(local().handle(), store, (scope, row) -> texts.resolve(
                JniSession.decode(scope, SessionApi.Scope.class), JniSession.decode(row, SessionApi.Message.class)));
        sessionCheckpoint = true;
        return this;
    }

    /** 首次开会话前固定合并窗口，单位为毫秒，两个参数均须非负。 */
    public DuplexReActAgent forSessions(long waitMs, long extendMs) {
        configure(Map.of("mergeWaitMs", waitMs, "mergeWindowExtendMs", extendMs));
        return this;
    }

    /** 创建本地会话的作用域。SDK 宿主使用自身的完整 Scope。 */
    public SessionApi.Scope scope(String sessionId) {
        local().handle();
        return new SessionApi.Scope("local", getCard().getId(), "local", sessionId);
    }

    /** 打开或复用本代会话。本地输入先绑定端点，再通过 Session.submit 进入正式轮。 */
    public CompletionStage<SessionApi.Session> openSession(SessionApi.Scope scope, Map<String,String> context) {
        // ANDROID_PROFILE_BEGIN:session
        if (engine != null) return sessions().openSession(scope, context);
        // ANDROID_PROFILE_END
        if (!scope.equals(scope(scope.sessionId()))) throw new IllegalArgumentException("Unexpected local scope");
        return localSessions.openSession(scope, context);
    }

    /**
     * 在本地会话绑定本次输入。文本传非空 query，语音另传 PCM16 和音频模型选项。
     * 语音 config 指定非空 interruptibleTool 时，可抢占并重合并同名工具的未播报终态回执，默认排队。
     * 观察者在原生工作线程接收 calls、result、seal 和 batch，不能等待同一会话。
     * batch 返回当前工具批次的模板答复，返回 null 沿用已配置的模型策略。
     * 调用方在提交完成或放弃输入时须关闭返回的端点。
     */
    public SessionEngine.Invocation bind(SessionApi.Session session, String turnId, Map<String,Object> message,
                                         byte[] pcm, String config, Function<String,String> observer) {
        return bind(session, turnId, message, pcm, config, observer, null);
    }

    /**
     * 绑定输入和可选语音拒识器。只有提交语音后才会在正式用户轮中与音频模型并发调用。
     * 拒识器应异步返回静默且无工具的 HIT，其余结果沿用模型。普通文本不使用该回调。
     * 观察者的事件与生命周期同不带拒识器的重载，seal 的 matcher 指明获胜的匹配器。
     */
    public SessionEngine.Invocation bind(SessionApi.Session session, String turnId, Map<String,Object> message,
                                         byte[] pcm, String config, Function<String,String> observer,
                                         SessionApi.Matcher rejector) {
        local().handle();
        return localSessions.bind(session, turnId, encode(message), pcm, config, observer, rejector);
    }

    private JniDuplexReActAgent local() {
        if (agent == null) throw new IllegalStateException("Use openSession with the full Scope");
        return agent;
    }

    String handle() {
        return local().handle();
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
        local().releaseSession(sessionId);
        if (!sessionCheckpoint) {
            Runner.release(sessionId);
        }
    }

    @Override
    public AbilityManager getAbilityManager() {
        return abilities;
    }

    /**
     * 首次打开本地会话前可设置 mergeWaitMs 与 mergeWindowExtendMs（非负毫秒），
     * 及可选布尔值 timeoutSettleEnabled（默认 true）。已打开的会话保留原有配置。
     * @throws IllegalArgumentException 设置无效或窗口为负数
     */
    @Override
    public BaseAgent configure(Object value) {
        if (value instanceof DuplexControllerConfig) {
            return this;
        }
        if (value instanceof Map<?, ?> options && options.size() == 1
                && Boolean.TRUE.equals(options.get("enableSessionUaAtomicity"))) {
            return this;
        }
        if (value instanceof Map<?, ?> window && isWindow(window)) {
            boolean progress = !Boolean.FALSE.equals(window.get("timeoutSettleEnabled"));
            local().configureWindow(millis(window.get("mergeWaitMs")),
                    millis(window.get("mergeWindowExtendMs")), progress);
            return this;
        }
        throw new IllegalArgumentException("Invalid duplex session settings");
    }

    private static boolean isWindow(Map<?, ?> settings) {
        if (!settings.containsKey("mergeWaitMs") || !settings.containsKey("mergeWindowExtendMs")) {
            return false;
        }
        return settings.size() == 2
                || settings.size() == 3 && settings.get("timeoutSettleEnabled") instanceof Boolean;
    }

    private static long millis(Object value) {
        if (value instanceof Long || value instanceof Integer
                || value instanceof Short || value instanceof Byte) {
            long duration = ((Number) value).longValue();
            if (duration >= 0) {
                return duration;
            }
        }
        throw new IllegalArgumentException("Merge durations must be non-negative integer milliseconds");
    }

    @Override
    public Object getConfig() {
        return config;
    }

    @Override
    public Object invoke(Object inputs, Session session) {
        return readResult(local().invoke(request(inputs, session), session.getSessionId()));
    }

    @Override
    public Iterator<Object> stream(Object inputs, Session session, List<StreamMode> modes) {
        Object frames = readResult(local().stream(request(inputs, session), session.getSessionId()));
        if (frames instanceof List<?> list) {
            return list.stream().map(Object.class::cast).iterator();
        }
        throw new IllegalStateException("Invalid duplex stream response");
    }

    private String request(Object inputs, Session session) {
        local().handle();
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
        // ANDROID_PROFILE_BEGIN:session
        if (engine != null) {
            engine.stop("CANCEL").toCompletableFuture().join();
            return;
        }
        // ANDROID_PROFILE_END
        agent.close();
    }
}
