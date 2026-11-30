/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.controller.modules.TaskFilter;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.matcher.MatchContext;
import com.openjiuwen.core.duplexagent.matcher.MatchResult;
import com.openjiuwen.core.duplexagent.matcher.TaskMatcher;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

import java.lang.reflect.Field;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertNotNull;

/**
 * Live thin-shell smoke: SystemAgent-shaped matcher dual-write + rust invoke.
 *
 * <pre>mvn test -Dtest=SystemAgentMatcherSpikeTest -Dsurefire.excludedGroups= -Dsurefire.groups=spike</pre>
 */
@Tag("spike")
class SystemAgentMatcherSpikeTest {

    private static final String PROVIDER = System.getenv().getOrDefault("DEEPSEEK_PROVIDER", "OpenAI");
    private static final String API_KEY = System.getenv("DEEPSEEK_API_KEY");
    private static final String API_BASE =
            System.getenv().getOrDefault("DEEPSEEK_API_BASE", "https://api.deepseek.com");
    private static final String MODEL_NAME =
            System.getenv().getOrDefault("DEEPSEEK_MODEL", "deepseek-v4-flash");

    @Test
    void spike_weatherCarControlAndChat() {
        Assumptions.assumeTrue(API_KEY != null && !API_KEY.isBlank(),
                "DEEPSEEK_API_KEY env var must be set");

        ReActAgentConfig rc = new ReActAgentConfig();
        rc.configureModelClient(PROVIDER, API_KEY, API_BASE, MODEL_NAME, false);
        ReactRuntimeConfig runtimeConfig = new ReactRuntimeConfig(
                rc, "You are SystemAgent. Answer briefly.");

        AgentCard card = new AgentCard();
        card.setId("system_spike");
        card.setName("system_spike");
        card.setDescription("SystemAgent matcher dual-write spike");

        SpikeSystemAgent agent = new SpikeSystemAgent(card, runtimeConfig);
        Object jniAgent = reflectField(agent, "jniAgent");
        System.out.println("[sys-spike] jniAgent=" + jniAgent);
        assertNotNull(jniAgent, "rust handle must be live");

        DuplexControllerConfig cfg = new DuplexControllerConfig();
        cfg.setEnableParallelCoordination(true);
        cfg.setAllowParallelSessionQueries(true);
        agent.configure(cfg);
        System.out.println("[sys-spike] parallel coordination enabled + configure synced");

        Session session = stubSession("sys-spike-session");

        // Phase-4b: Bridging executeSingleToolCall → executeTools JNI.
        smokeExecuteToolsViaAbilityManager(agent, session);

        invokeAndRecord(agent, "北京今天天气怎么样", "sys-weather", session);
        invokeAndRecord(agent, "打开空调", "sys-car-control", session);
        invokeAndRecord(agent, "用一句话介绍你自己", "sys-chat", session);

        System.out.println("[sys-spike] thin-shell smoke done (Java EQ/scheduler removed)");
    }

    private static void smokeExecuteToolsViaAbilityManager(DuplexReActAgent agent, Session session) {
        com.openjiuwen.core.foundation.tool.ToolCard card =
                new com.openjiuwen.core.foundation.tool.ToolCard();
        card.setId("echo_tool");
        card.setName("echo_tool");
        card.setDescription("echo text");
        card.setInputParams(Map.of(
                "type", "object",
                "properties", Map.of("text", Map.of("type", "string")),
                "required", List.of("text")));
        agent.getAbilityManager().add(card);
        com.openjiuwen.core.foundation.tool.function.LocalFunction echo =
                new com.openjiuwen.core.foundation.tool.function.LocalFunction(
                        card, inputs -> Map.of("output", "echo:" + inputs.get("text")));
        com.openjiuwen.core.runner.Runner.resourceMgr().addTool(echo, agent.getCard().getId());

        ToolCall call = new ToolCall();
        call.setId("echo-1");
        call.setName("echo_tool");
        call.setArguments("{\"text\":\"thin-shell\"}");
        var entry = agent.getAbilityManager().executeSingleToolCall(call, session, agent.getCard().getId());
        System.out.println("[sys-spike] executeSingleToolCall via Bridging result=" + entry.result());
        assertNotNull(entry);
        assertNotNull(entry.result());
    }

    private static void invokeAndRecord(
            DuplexReActAgent agent, String query, String label, Session session) {
        Map<String, Object> inputs = new LinkedHashMap<>();
        inputs.put("query", query);
        inputs.put("conversation_id", "sys-spike-" + label);
        try {
            Object result = agent.invoke(inputs, session);
            System.out.println("[sys-spike] " + label + " query=" + query);
            System.out.println("[sys-spike] " + label + " result=" + result);
        } catch (Throwable t) {
            System.out.println("[sys-spike] " + label + " THREW: " + t);
            Throwable c = t.getCause();
            while (c != null) {
                System.out.println("[sys-spike] " + label + " cause: " + c);
                c = c.getCause();
            }
        }
    }

    private static Object reflectField(Object target, String name) {
        Class<?> c = target.getClass();
        while (c != null) {
            try {
                Field f = c.getDeclaredField(name);
                f.setAccessible(true);
                return f.get(target);
            } catch (NoSuchFieldException e) {
                c = c.getSuperclass();
            } catch (IllegalAccessException e) {
                return "access-failed:" + e.getMessage();
            }
        }
        return null;
    }

    private static Session stubSession(String id) {
        return new Session() {
            @Override
            public String getSessionId() {
                return id;
            }

            @Override
            public void updateState(Map<String, Object> updates) {
            }

            @Override
            public Object getState(String key) {
                return null;
            }
        };
    }

    /**
     * Mirrors demo {@code SystemAgent}: no-arg configureMatchers + weather/car matchers.
     */
    static final class SpikeSystemAgent extends DuplexReActAgent {
        SpikeSystemAgent(AgentCard card, ReactRuntimeConfig runtimeConfig) {
            super(card, runtimeConfig, null);
        }

        @Override
        protected void configureMatchers() {
            addMatcher(new TaskMatcher() {
                @Override
                public int getPriority() {
                    return 1;
                }

                @Override
                public String getMatcherId() {
                    return "qa_weather";
                }

                @Override
                public MatchResult match(String query, MatchContext context) {
                    if (query != null && query.contains("天气")) {
                        return MatchResult.qaMatched(
                                getMatcherId(), getPriority(), "北京今天晴天，气温 22°C，适合出行。");
                    }
                    return MatchResult.noMatch(getMatcherId(), getPriority());
                }

                @Override
                public List<ToolCall> buildToolCalls(
                        MatchResult result, MatchContext context, Task task) {
                    return List.of();
                }
            });
            addMatcher(new TaskMatcher() {
                @Override
                public int getPriority() {
                    return 2;
                }

                @Override
                public String getMatcherId() {
                    return "car_control_matcher";
                }

                @Override
                public MatchResult match(String query, MatchContext context) {
                    if (query != null && query.contains("空调") && query.contains("打开")) {
                        return MatchResult.matched(
                                getMatcherId(),
                                getPriority(),
                                "car_control",
                                Map.of("action", "open", "target", "ac", "raw_query", query));
                    }
                    return MatchResult.noMatch(getMatcherId(), getPriority());
                }

                @Override
                public List<ToolCall> buildToolCalls(
                        MatchResult result, MatchContext context, Task task) {
                    if (!result.matched() || result.params() == null) {
                        return List.of();
                    }
                    ToolCall call = new ToolCall();
                    call.setId(getMatcherId());
                    call.setName("car_control");
                    call.setArguments(
                            "{\"action\":\"" + result.params().get("action")
                                    + "\",\"target\":\"" + result.params().get("target") + "\"}");
                    return List.of(call);
                }
            });
            addTaskExecutor("car_control", CarControlLikeExecutor::new);
        }
    }

    static final class CarControlLikeExecutor extends TaskExecutor {
        CarControlLikeExecutor(TaskExecutorDependencies dependencies) {
            super(dependencies);
        }

        @Override
        public Iterator<ControllerOutputChunk> executeAbility(String taskId, AgentSessionApi session) {
            List<Task> tasks = taskManager.getTask(TaskFilter.byTaskId(taskId));
            String message = "Car control executed: open ac";
            if (!tasks.isEmpty() && tasks.get(0).getInputs() != null && !tasks.get(0).getInputs().isEmpty()) {
                Object first = tasks.get(0).getInputs().get(0);
                if (first instanceof ToolCall tc && tc.getArguments() != null) {
                    message = "Car control executed from args: " + tc.getArguments();
                }
            }
            return List.of(
                    new ControllerOutputChunk(
                            0,
                            new ControllerOutputPayload(ControllerOutputPayload.TASK_PROCESSING, List.of()),
                            false),
                    new ControllerOutputChunk(
                            1,
                            new ControllerOutputPayload(
                                    EventType.TASK_COMPLETION,
                                    List.of(new DataFrame.TextDataFrame(message))),
                            true)
            ).iterator();
        }

        @Override
        public PauseCheckResult canPause(String taskId, AgentSessionApi session) {
            return new PauseCheckResult(false, "n/a");
        }

        @Override
        public boolean pause(String taskId, AgentSessionApi session) {
            return false;
        }

        @Override
        public CancelCheckResult canCancel(String taskId, AgentSessionApi session) {
            return new CancelCheckResult(false, "n/a");
        }

        @Override
        public boolean cancel(String taskId, AgentSessionApi session) {
            return false;
        }
    }
}
