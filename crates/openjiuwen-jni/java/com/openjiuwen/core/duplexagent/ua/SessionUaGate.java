/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.ua;

import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.locks.Condition;
import java.util.concurrent.locks.ReentrantLock;

/**
 * Per-session turn gate: later queries await prior turn U+A commit before proceeding.
 * <p>Thin-shell: rust owns live UA ordering; this Java gate remains for hollow
 * {@code DuplexController} / java-legacy matcher paths.
 */
public final class SessionUaGate {

    private static final String STATE_NEXT_TURN = "next_turn";
    private static final String STATE_LAST_COMPLETED = "last_completed";
    private static final String STATE_SKIPPED = "skipped";

    private final ConcurrentHashMap<String, SessionState> sessions = new ConcurrentHashMap<>();

    public int registerTurn(String sessionId) {
        SessionState state = sessions.computeIfAbsent(sessionId, ignored -> new SessionState());
        state.lock.lock();
        try {
            return state.nextTurn++;
        } finally {
            state.lock.unlock();
        }
    }

    public void awaitPriorFirstA(String sessionId, int turnSeq) {
        if (turnSeq <= 0) {
            return;
        }
        SessionState state = sessions.computeIfAbsent(sessionId, ignored -> new SessionState());
        state.lock.lock();
        try {
            int prior = turnSeq - 1;
            while (state.lastCompletedTurn < prior && !state.skippedTurns.contains(prior)) {
                state.condition.await();
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } finally {
            state.lock.unlock();
        }
    }

    public void markFirstA(String sessionId, int turnSeq) {
        SessionState state = sessions.get(sessionId);
        if (state == null) {
            return;
        }
        state.lock.lock();
        try {
            state.lastCompletedTurn = Math.max(state.lastCompletedTurn, turnSeq);
            state.condition.signalAll();
        } finally {
            state.lock.unlock();
        }
    }

    public void markSkipped(String sessionId, int turnSeq, String reason) {
        SessionState state = sessions.get(sessionId);
        if (state == null) {
            return;
        }
        state.lock.lock();
        try {
            state.skippedTurns.add(turnSeq);
            state.condition.signalAll();
        } finally {
            state.lock.unlock();
        }
    }

    public void removeSession(String sessionId) {
        sessions.remove(sessionId);
    }

    public void loadState(String sessionId, Map<String, Object> blob) {
        if (sessionId == null || blob == null || blob.isEmpty()) {
            return;
        }
        SessionState state = sessions.computeIfAbsent(sessionId, ignored -> new SessionState());
        state.lock.lock();
        try {
            Object next = blob.get(STATE_NEXT_TURN);
            if (next instanceof Number number) {
                state.nextTurn = number.intValue();
            }
            Object completed = blob.get(STATE_LAST_COMPLETED);
            if (completed instanceof Number number) {
                state.lastCompletedTurn = number.intValue();
            }
            Object skipped = blob.get(STATE_SKIPPED);
            if (skipped instanceof Iterable<?> iterable) {
                state.skippedTurns.clear();
                for (Object value : iterable) {
                    if (value instanceof Number number) {
                        state.skippedTurns.add(number.intValue());
                    }
                }
            }
        } finally {
            state.lock.unlock();
        }
    }

    public Map<String, Object> exportState(String sessionId) {
        SessionState state = sessions.get(sessionId);
        if (state == null) {
            return Map.of();
        }
        state.lock.lock();
        try {
            return Map.of(
                    STATE_NEXT_TURN, state.nextTurn,
                    STATE_LAST_COMPLETED, state.lastCompletedTurn,
                    STATE_SKIPPED, Set.copyOf(state.skippedTurns));
        } finally {
            state.lock.unlock();
        }
    }

    private static final class SessionState {
        private final ReentrantLock lock = new ReentrantLock();
        private final Condition condition = lock.newCondition();
        private int nextTurn;
        private int lastCompletedTurn = -1;
        private final Set<Integer> skippedTurns = new HashSet<>();
    }
}
