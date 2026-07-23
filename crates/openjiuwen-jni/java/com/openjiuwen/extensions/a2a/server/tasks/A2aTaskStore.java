/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.tasks;

import org.a2aproject.sdk.server.tasks.TaskStore;

/**
 * OpenJiuwen-facing A2A task persistence SPI.
 *
 * <p>Demo / Spring Boot starter code should depend on this type (not
 * {@link org.a2aproject.sdk.server.tasks.TaskStore} directly). Implementations may still
 * reuse the official SDK contract underneath.</p>
 */
public interface A2aTaskStore extends TaskStore {
}
