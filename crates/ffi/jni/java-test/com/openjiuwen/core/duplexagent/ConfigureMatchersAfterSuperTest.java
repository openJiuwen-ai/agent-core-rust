/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.matcher.MatchContext;
import com.openjiuwen.core.duplexagent.matcher.MatchResult;
import com.openjiuwen.core.duplexagent.matcher.TaskMatcher;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Mirrors demo {@code SystemAgent}: field used by {@code configureMatchers}
 * is assigned only after {@code super()}, then {@code configure(...)} runs.
 */
class ConfigureMatchersAfterSuperTest {

    @Test
    void configureReRunsMatchersAfterSubclassFieldsAssigned() {
        ReActAgentConfig rc = new ReActAgentConfig();
        rc.configureModelClient("OpenAI", "dummy-key", "http://127.0.0.1:9", "dummy", false);
        ReactRuntimeConfig runtimeConfig = new ReactRuntimeConfig(rc, "test");

        AgentCard card = new AgentCard();
        card.setId("late_flag_agent");
        card.setName("late_flag_agent");
        card.setDescription("late flag matcher test");

        LateFlagAgent agent = new LateFlagAgent(card, runtimeConfig);
        assertEquals(2, agent.configureMatchersCalls.get(),
                "configure() should invoke configureMatchers once after ctor (ctor call counted as 1)");
        assertTrue(agent.sawEnabledFlag.get(),
                "configure()-time configureMatchers must see flag assigned after super()");
    }

    static final class LateFlagAgent extends DuplexReActAgent {
        private final boolean enableExtraMatcher;
        // Must not rely on instance field initializers during super() — they run after.
        final AtomicInteger configureMatchersCalls;
        final AtomicBoolean sawEnabledFlag;

        LateFlagAgent(AgentCard card, ReactRuntimeConfig runtimeConfig) {
            super(card, runtimeConfig, null);
            this.configureMatchersCalls = new AtomicInteger(1); // ctor-time call already happened
            this.sawEnabledFlag = new AtomicBoolean(false);
            this.enableExtraMatcher = true;
            DuplexControllerConfig cfg = new DuplexControllerConfig();
            cfg.setEnableParallelCoordination(true);
            configure(cfg);
        }

        @Override
        protected void configureMatchers() {
            // During super(): counters may still be null (subclass fields not inited).
            if (configureMatchersCalls != null) {
                configureMatchersCalls.incrementAndGet();
            }
            if (enableExtraMatcher) {
                if (sawEnabledFlag != null) {
                    sawEnabledFlag.set(true);
                }
                addMatcher(new TaskMatcher() {
                    @Override
                    public int getPriority() {
                        return 2;
                    }

                    @Override
                    public String getMatcherId() {
                        return "late_extra_matcher";
                    }

                    @Override
                    public MatchResult match(String query, MatchContext context) {
                        return MatchResult.noMatch(getMatcherId(), getPriority());
                    }

                    @Override
                    public List<ToolCall> buildToolCalls(
                            MatchResult result, MatchContext context, Task task) {
                        return List.of();
                    }
                });
            }
        }
    }
}
