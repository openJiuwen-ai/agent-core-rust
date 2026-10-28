package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.fasterxml.jackson.annotation.JsonInclude.Include;
import com.fasterxml.jackson.annotation.JsonProperty;
import java.util.Map;

/**
 * Agent card signature, aligned with Rust {@code a2a::AgentCardSignature}.
 * {@code protected} is a Java keyword, so the record component is
 * {@code protectedHeader} with {@link JsonProperty}({@code "protected"}) to keep
 * the wire key aligned with Rust.
 */
@JsonInclude(Include.NON_NULL)
public record AgentCardSignature(
        @JsonProperty("protected") String protectedHeader,
        String signature,
        Map<String, Object> header
) {
}
