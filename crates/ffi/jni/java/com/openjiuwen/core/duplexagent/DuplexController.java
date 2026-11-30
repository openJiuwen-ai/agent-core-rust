/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.common.schema.BaseCard;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerAccess;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.controller.modules.TaskManager;

/**
 * Hollow thin-shell {@link Controller}: config holders only. Matcher
 * registration lives in the rust {@code matcher_registry} (JVM dual-write goes
 * through {@code JniDuplexReActAgent.addMatcher}, not a Java registry).
 * <p>
 * Java EQ / {@code DuplexTaskScheduler} / routing were removed; publish* and
 * stream go through the rust core (background progress publishers enqueue
 * synthetic events inside the rust {@code DuplexController}).
 */
public class DuplexController extends Controller {

    /**
     * {@code final}：{@link DuplexReActAgent} 在构造器里调用本方法（G.OBJ.02），
     * 不允许子类在构造期改写初始化时序。
     */
    @Override
    public final void init(
            BaseCard card,
            ControllerConfig config,
            Object abilityManager,
            ContextEngine contextEngine) {
        // Hollow: TaskManager only — no ParallelEventQueue / DuplexTaskScheduler.
        TaskManager taskManager = new TaskManager(config);
        ControllerAccess.initParallelComponents(new ControllerAccess.ParallelComponents(
                this, card, config, abilityManager, contextEngine, taskManager, null, null));
    }

    @Override
    public void setEventHandler(EventHandler eventHandler) {
        super.setEventHandler(eventHandler);
    }

    /** @deprecated Java EQ removed; no-op. */
    @Deprecated
    public void releaseBackgroundCompletionPin(String sessionId) {
    }

    EventQueue eventQueueOrNull() {
        return ControllerAccess.eventQueue(this);
    }
}
