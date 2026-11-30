/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

/**
 * The ability a component is registered with.
 * <p>
 * The wire spelling ({@link #toInternal()}) is what the Rust registration
 * accepts — lower case, exactly {@code invoke} / {@code stream} / {@code collect}
 * / {@code transform}.
 * <p>
 * The thin shell runs one component callback per registered node, so the
 * ability decides which method of a {@link ComponentExecutable} the engine's
 * call is dispatched to ({@link ComponentExecutable#run}).
 */
public enum ComponentAbility {

    INVOKE("invoke"),
    STREAM("stream"),
    COLLECT("collect"),
    TRANSFORM("transform");

    private final String internal;

    ComponentAbility(String internal) {
        this.internal = internal;
    }

    /**
     * The wire spelling the engine's registration expects (lower case).
     */
    public String toInternal() {
        return internal;
    }

    /**
     * Read a wire spelling (case-insensitive).
     *
     * @param name the ability name
     * @return the matching ability, or null when the name is absent or unknown
     */
    public static ComponentAbility fromInternal(String name) {
        if (name == null || name.isEmpty()) {
            throw new IllegalStateException("fromInternal() returned no value");
        }
        for (ComponentAbility ability : values()) {
            if (ability.internal.equalsIgnoreCase(name) || ability.name().equalsIgnoreCase(name)) {
                return ability;
            }
        }
        throw new IllegalStateException("fromInternal() returned no value");
    }

    @Override
    public String toString() {
        return internal;
    }
}
