package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.fasterxml.jackson.annotation.JsonInclude.Include;
import java.util.List;

/**
 * Agent skill, aligned with Rust {@code a2a::AgentSkill}. {@code id} / {@code name}
 * / {@code description} / {@code tags} are required; the rest are nullable +
 * skipped when null. {@code tags} defaults to empty for robustness.
 */
@JsonInclude(Include.NON_NULL)
public record AgentSkill(
        String id,
        String name,
        String description,
        List<String> tags,
        List<String> examples,
        List<String> inputModes,
        List<String> outputModes,
        List<SecurityRequirement> securityRequirements
) {
    public AgentSkill {
        if (tags == null) tags = List.of();
    }
}
