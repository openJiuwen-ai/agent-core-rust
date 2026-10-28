package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.fasterxml.jackson.annotation.JsonInclude.Include;
import java.util.List;
import java.util.Map;

/**
 * Local AgentCard POJO, field-for-field aligned with Rust {@code a2a::AgentCard}
 * (14 fields, camelCase wire). Replaces {@code org.a2aproject.sdk.spec.AgentCard}
 * (D3, Option B). Excludes the 3 Java SDK legacy fields ({@code url} /
 * {@code preferredTransport} / {@code additionalInterfaces}) - the Rust LF SDK
 * has none, and the wire is produced by the Rust server (stage B) via serde.
 *
 * <p>Nullable fields use boxed types + {@link Include#NON_NULL} to mirror Rust
 * {@code Option<T>} + {@code skip_serializing_if = "Option::is_none"}. List
 * fields default to empty (mirrors Rust
 * {@code deserialize_vec_null_as_default} on {@code skills}) for robustness
 * against null JSON inputs.
 */
@JsonInclude(Include.NON_NULL)
public record AgentCard(
        String name,
        String description,
        String version,
        List<AgentInterface> supportedInterfaces,
        AgentCapabilities capabilities,
        List<String> defaultInputModes,
        List<String> defaultOutputModes,
        List<AgentSkill> skills,
        AgentProvider provider,
        String documentationUrl,
        String iconUrl,
        Map<String, SecurityScheme> securitySchemes,
        List<SecurityRequirement> securityRequirements,
        List<AgentCardSignature> signatures
) {
    public AgentCard {
        if (name == null) name = "unknown";
        if (description == null) description = "";
        if (version == null) version = "1.0.0";
        if (supportedInterfaces == null) supportedInterfaces = List.of();
        if (defaultInputModes == null) defaultInputModes = List.of();
        if (defaultOutputModes == null) defaultOutputModes = List.of();
        if (skills == null) skills = List.of();
    }
}
