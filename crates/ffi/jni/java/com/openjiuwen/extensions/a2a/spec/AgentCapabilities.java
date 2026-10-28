package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.fasterxml.jackson.annotation.JsonInclude.Include;
import java.util.List;

/**
 * Agent capabilities, aligned with Rust {@code a2a::AgentCapabilities}. All
 * fields are {@code Option<T>} in Rust with {@code skip_serializing_if}, so
 * here they use boxed {@link Boolean} (NOT primitive {@code boolean} - the
 * Java SDK's primitive booleans always emit {@code true}/{@code false}, which
 * diverges from Rust's omit-when-None wire).
 */
@JsonInclude(Include.NON_NULL)
public record AgentCapabilities(
        Boolean streaming,
        Boolean pushNotifications,
        List<AgentExtension> extensions,
        Boolean extendedAgentCard
) {
}
