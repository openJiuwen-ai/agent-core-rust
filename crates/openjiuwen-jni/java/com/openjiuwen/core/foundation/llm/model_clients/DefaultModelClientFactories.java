/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.foundation.llm.model_clients;

import com.openjiuwen.core.foundation.llm.Model;

/**
 * Registers the built-in model client factories.
 * <p>
 * <b>Phase 3c state:</b> signature mirrors agent-core-java verbatim, but the
 * concrete factory/client classes ({@code OpenAiModelClientFactory},
 * {@code DashScopeModelClientFactory}, ...) are not yet ported. This method
 * is a no-op until Phase 3d wires the Rust-backed model clients. Until then,
 * {@link Model} construction will surface {@code MODEL_PROVIDER_INVALID} at
 * runtime for any provider — acceptable because Phase 3c is compile-time only.
 */
public final class DefaultModelClientFactories {

    private static volatile boolean registered;

    private DefaultModelClientFactories() {
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public static synchronized void ensureRegistered() {
        if (registered) {
            return;
        }
        // Phase 3d: Model.registerFactory(new OpenAiModelClientFactory());
        //          Model.registerFactory(new OpenRouterModelClientFactory());
        //          Model.registerFactory(new SiliconFlowModelClientFactory());
        //          Model.registerFactory(new DashScopeModelClientFactory());
        //          Model.registerFactory(new InferenceAffinityModelClientFactory("InferenceAffinity"));
        //          Model.registerFactory(new InferenceAffinityModelClientFactory("inference_affinity"));
        registered = true;
    }
}
