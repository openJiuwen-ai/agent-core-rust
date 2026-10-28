package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.fasterxml.jackson.annotation.JsonInclude.Include;

/**
 * Agent interface, aligned with Rust {@code a2a::AgentInterface}. Wire is
 * camelCase ({@code url} / {@code protocolBinding} / {@code protocolVersion} /
 * {@code tenant}); {@code tenant} is nullable + skipped when null (Rust
 * serializes only when {@code Some}).
 */
@JsonInclude(Include.NON_NULL)
public record AgentInterface(
        String url,
        String protocolBinding,
        String protocolVersion,
        String tenant
) {
    public AgentInterface {
        if (protocolVersion == null || protocolVersion.isEmpty()) {
            // Matches Java SDK CURRENT_PROTOCOL_VERSION; Rust has no default but
            // always serializes a concrete value.
            protocolVersion = "1.0";
        }
    }
}
