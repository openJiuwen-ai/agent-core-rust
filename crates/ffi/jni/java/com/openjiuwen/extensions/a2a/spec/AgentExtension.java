package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.fasterxml.jackson.annotation.JsonInclude.Include;
import java.util.Map;

/**
 * Agent extension, aligned with Rust {@code a2a::AgentExtension}. {@code uri}
 * is required; the rest are nullable + skipped when null. {@code required} uses
 * boxed {@link Boolean} to mirror Rust {@code Option<bool>}.
 */
@JsonInclude(Include.NON_NULL)
public record AgentExtension(
        String uri,
        String description,
        Boolean required,
        Map<String, Object> params
) {
}
