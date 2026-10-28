package com.openjiuwen.extensions.a2a.spec;

/**
 * Agent provider, aligned with Rust {@code a2a::AgentProvider}. Both fields
 * are required (non-Option in Rust).
 */
public record AgentProvider(
        String organization,
        String url
) {
}
