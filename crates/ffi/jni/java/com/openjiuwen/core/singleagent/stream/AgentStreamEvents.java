/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.stream;

import java.util.Iterator;
import java.util.NoSuchElementException;

/**
 * Utilities for consuming {@link AgentStreamEvent} iterators.
 */
public final class AgentStreamEvents {

    private AgentStreamEvents() {
    }

    public static Iterator<AgentStreamEvent> cast(Iterator<Object> delegate) {
        return new Iterator<>() {
            private AgentStreamEvent nextEvent;

            @Override
            public boolean hasNext() {
                if (nextEvent != null) {
                    return true;
                }
                while (delegate.hasNext()) {
                    Object item = delegate.next();
                    if (item instanceof AgentStreamEvent event) {
                        nextEvent = event;
                        return true;
                    }
                }
                return false;
            }

            @Override
            public AgentStreamEvent next() {
                if (!hasNext()) {
                    throw new NoSuchElementException();
                }
                AgentStreamEvent current = nextEvent;
                nextEvent = null;
                return current;
            }
        };
    }
}
