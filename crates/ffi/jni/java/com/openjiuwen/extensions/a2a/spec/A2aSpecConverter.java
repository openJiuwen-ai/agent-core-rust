/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.DeserializationFeature;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.List;

/**
 * Bridges the local {@code com.openjiuwen.extensions.a2a.spec} POJOs (aligned
 * with the Rust LF SDK wire) and the Java A2A SDK {@code org.a2aproject.sdk.spec}
 * records retained by the server bridge (stage B removes the SDK entirely).
 *
 * <p>Stage A uses this so the Spring Boot starter can depend on the local spec
 * POJOs only (4.1/4.4), while {@code OpenJiuwenA2aServer} /
 * {@code A2aAgentCardBuilder} keep building SDK
 * {@link org.a2aproject.sdk.spec.AgentCard} for the JSON-RPC handler until
 * stage B.
 *
 * <p>Conversion leans on Jackson {@link ObjectMapper#convertValue}: the local
 * records share field names with the SDK records (camelCase wire), and
 * {@code FAIL_ON_UNKNOWN_PROPERTIES} is disabled so the 3 SDK legacy fields
 * ({@code url} / {@code preferredTransport} / {@code additionalInterfaces})
 * are dropped when converting to the local 14-field {@link AgentCard}.
 */
public final class A2aSpecConverter {

    private static final ObjectMapper MAPPER = new ObjectMapper()
            .configure(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES, false);

    private A2aSpecConverter() {
    }

    /**
     * SDK {@link org.a2aproject.sdk.spec.AgentCard} -> local {@link AgentCard}
     * (4.1: {@code AgentCardController} returns the local POJO). The 3 SDK legacy
     * fields are dropped via {@code FAIL_ON_UNKNOWN_PROPERTIES=false}.
     */
    public static AgentCard toLocalCard(org.a2aproject.sdk.spec.AgentCard sdk) {
        if (sdk == null) {
            throw new IllegalStateException("toLocalCard() returned no value");
        }
        return MAPPER.convertValue(sdk, AgentCard.class);
    }

    /**
     * Local {@link AgentCapabilities} -> SDK
     * {@link org.a2aproject.sdk.spec.AgentCapabilities} (4.4:
     * {@code A2aAgentCardBuilder} accepts the local POJO and builds the SDK card
     * for the JSON-RPC handler). Boxed {@code Boolean} -> primitive
     * {@code boolean} (null treated as {@code false}); {@code extensions} is
     * round-tripped via Jackson so nested types stay aligned.
     */
    public static org.a2aproject.sdk.spec.AgentCapabilities toSdkCapabilities(AgentCapabilities local) {
        if (local == null) {
            throw new IllegalStateException("toSdkCapabilities() returned no value");
        }
        boolean streaming = local.streaming() != null && local.streaming();
        boolean pushNotifications = local.pushNotifications() != null && local.pushNotifications();
        boolean extendedAgentCard = local.extendedAgentCard() != null && local.extendedAgentCard();
        List<org.a2aproject.sdk.spec.AgentExtension> extensions = toSdkExtensions(local.extensions());
        return org.a2aproject.sdk.spec.AgentCapabilities.builder()
                .streaming(streaming)
                .pushNotifications(pushNotifications)
                .extendedAgentCard(extendedAgentCard)
                .extensions(extensions)
                .build();
    }

    /**
     * 本地 {@link AgentExtension} 列表 -> SDK 扩展列表。
     *
     * @param extensions 本地扩展列表，可为 null
     * @return SDK 扩展列表；入参为 null 时返回 null
     */
    private static List<org.a2aproject.sdk.spec.AgentExtension> toSdkExtensions(
            List<AgentExtension> extensions) {
        if (extensions == null) {
            return null;
        }
        return MAPPER.convertValue(extensions,
                new TypeReference<List<org.a2aproject.sdk.spec.AgentExtension>>() {});
    }

    /**
     * Local {@link AgentSkill} -> SDK {@link org.a2aproject.sdk.spec.AgentSkill}
     * (4.4: {@code A2aAgentCardBuilder} accepts the local POJO).
     * {@code securityRequirements} is round-tripped via Jackson.
     */
    public static org.a2aproject.sdk.spec.AgentSkill toSdkSkill(AgentSkill local) {
        if (local == null) {
            throw new IllegalStateException("toSdkSkill() returned no value");
        }
        return org.a2aproject.sdk.spec.AgentSkill.builder()
                .id(local.id())
                .name(local.name())
                .description(local.description())
                .tags(local.tags())
                .examples(local.examples())
                .inputModes(local.inputModes())
                .outputModes(local.outputModes())
                .securityRequirements(local.securityRequirements() == null ? null
                        : MAPPER.convertValue(local.securityRequirements(),
                                new TypeReference<List<org.a2aproject.sdk.spec.SecurityRequirement>>() {}))
                .build();
    }
}
