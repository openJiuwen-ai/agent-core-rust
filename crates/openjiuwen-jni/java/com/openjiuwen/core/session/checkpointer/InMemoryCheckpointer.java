/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.session.checkpointer;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.session.BaseSession;
import com.openjiuwen.jni.JniInMemoryCheckpointer;

import java.util.Map;

/**
 * In-memory checkpointer storing session state in a Rust-backed map.
 *
 * <p>The state store ({@code sessionId -> state JSON}) lives in Rust at
 * {@code jni_inmemory_checkpointer.rs}, held behind a registry handle; this
 * class is a thin delegation glue layer (core rule: Rust implements behaviour,
 * Java is a thin delegation glue layer).
 *
 * <p>The recoverable state is the session's {@link
 * com.openjiuwen.core.session.state.RecoverableState#getState()} snapshot
 * ({@code {global_state: {...}, agent_state: {...}}}), serialised to JSON on
 * save and deserialised back into the session via {@code setState} on recover.
 *
 * <p>The checkpoint <b>deferral</b> logic (skip {@code postAgentExecute} while
 * sibling streams remain active) lives in the task-scoped
 * {@code TaskScopedAgentSessionApi.postRun}, not here - this class only provides
 * the save/recover/release primitives. {@code preAgentExecute} recovers prior
 * state (no-op when none); {@code postAgentExecute} saves current state;
 * {@code release} drops it.
 */
public class InMemoryCheckpointer implements Checkpointer {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final String handle;

    /**
     * Create a fresh Rust-backed in-memory state store.
     */
    public InMemoryCheckpointer() {
        this.handle = JniInMemoryCheckpointer.nativeCreate();
    }

    @Override
    public void preAgentExecute(BaseSession session, Object inputs) {
        if (session == null || session.state() == null) {
            return;
        }
        String sessionId = session.sessionId();
        String stateJson = JniInMemoryCheckpointer.nativeRecover(handle, sessionId);
        if (stateJson == null || stateJson.isEmpty()) {
            return;
        }
        try {
            @SuppressWarnings("unchecked")
            Map<String, Object> state = MAPPER.readValue(stateJson, Map.class);
            session.state().setState(state);
        } catch (Exception e) {
            // Best effort: a failed recover must not crash the agent loop.
        }
    }

    @Override
    public void postAgentExecute(BaseSession session) {
        if (session == null || session.state() == null) {
            return;
        }
        String sessionId = session.sessionId();
        Map<String, Object> state = session.state().getState();
        try {
            String json = MAPPER.writeValueAsString(state);
            JniInMemoryCheckpointer.nativeSave(handle, sessionId, json);
        } catch (Exception e) {
            // Best effort: a failed save must not crash the agent loop.
        }
    }

    @Override
    public void save(String sessionId, Object state) {
        try {
            String json = state != null ? MAPPER.writeValueAsString(state) : "null";
            JniInMemoryCheckpointer.nativeSave(handle, sessionId, json);
        } catch (Exception e) {
            // Best effort: a failed save must not crash the caller.
        }
    }

    @Override
    public Object recover(String sessionId) {
        String json = JniInMemoryCheckpointer.nativeRecover(handle, sessionId);
        if (json == null || json.isEmpty()) {
            return null;
        }
        try {
            return MAPPER.readValue(json, Object.class);
        } catch (Exception e) {
            return null;
        }
    }

    @Override
    public void clear(String sessionId) {
        JniInMemoryCheckpointer.nativeRelease(handle, sessionId);
    }

    /**
     * Drop the persisted state for {@code sessionId}.
     *
     * @param sessionId the session id whose state should be released
     */
    public void release(String sessionId) {
        JniInMemoryCheckpointer.nativeRelease(handle, sessionId);
    }
}
