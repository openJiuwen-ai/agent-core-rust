/*
 * agent-core-rust - API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent.agents;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;

import com.fasterxml.jackson.annotation.JsonInclude;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * ReActAgent Configuration.
 * <p>
 * Mirrors agent-core-java's {@code ReActAgentConfig} with builder pattern
 * and chainable configuration methods.
 *
 * <p>{@code @JsonInclude(NON_NULL)}: when the rust thin shell serializes this
 * config (snake_case via {@code ReActControllerAgent.SNAKE_MAPPER}) for the
 * JNI boundary, null fields are OMITTED rather than emitted as JSON null.
 * Rust's {@code ReActAgentConfig} has {@code #[serde(default)]} on every
 * field, but serde's {@code default} only rescues a MISSING field — an
 * explicit JSON {@code null} into a {@code Vec<ProcessorSpec>} /
 * {@code ContextEngineConfig} (non-Option sequence/struct types) fails the
 * whole {@code from_value} wholesale, which (via {@code .ok().unwrap_or_default()})
 * discards the {@code model_client_config} too and trips
 * {@code "model_client_config is required"} at {@code ReactLoop} init.
 * Omitting nulls lets rust's {@code #[serde(default)]} supply
 * {@code Vec::new()} / {@code None} instead. See
 * {@code .plan-phase2d-spike-results.md} (core-rust-sink 2c-α).
 */
@JsonInclude(JsonInclude.Include.NON_NULL)
public class ReActAgentConfig {

    private String memScopeId = "";
    private String modelName = "";
    private String modelProvider = "openai";
    private String apiKey = "";
    private String apiBase = "";
    /** Connection-level model client config; when set via builder, takes precedence over the primitive fields. */
    private ModelClientConfig modelClientConfig;
    /** Per-request model config; when set via builder, takes precedence over {@code modelName}. */
    private ModelRequestConfig modelConfigObj;
    private String promptTemplateName = "";
    private List<Map<String, String>> promptTemplate = new ArrayList<>();
    private int maxIterations = 5;
    private Map<String, Object> customHeaders;
    /** Context processors declared as raw maps (converted to ProcessorSpec by the consumer). */
    private List<Object> contextProcessors;
    /** Sys-operation id - set by jiuwen_sa_java before configure() so lazyInitSkill builds the SkillManager. */
    private String sysOperationId;

    // ========== Builder ==========

    public static Builder builder() { return new Builder(); }

    public static class Builder {
        private String memScopeId = "";
        private String modelName = "";
        private String modelProvider = "openai";
        private String apiKey = "";
        private String apiBase = "";
        private ModelClientConfig modelClientConfig;
        private ModelRequestConfig modelConfigObj;
        private String promptTemplateName = "";
        private List<Map<String, String>> promptTemplate = new ArrayList<>();
        private int maxIterations = 5;
        private Map<String, Object> customHeaders;
        private List<Object> contextProcessors;

        public Builder memScopeId(String memScopeId) { this.memScopeId = memScopeId; return this; }
        public Builder modelName(String modelName) { this.modelName = modelName; return this; }
        public Builder modelProvider(String modelProvider) { this.modelProvider = modelProvider; return this; }
        public Builder apiKey(String apiKey) { this.apiKey = apiKey; return this; }
        public Builder apiBase(String apiBase) { this.apiBase = apiBase; return this; }
        /**
         * Set the connection-level model client config directly.
         * <p>
         * Mirrors agent-core-java's Lombok-generated {@code modelClientConfig} builder
         * method. When set, its provider/key/base are also synced into the primitive
         * fields (mirroring the original's configure()-time merge) so that
         * {@link #getModelProvider()}/{@link #getApiKey()}/{@link #getApiBase()} and
         * {@link #toConfigMap()} stay consistent.
         */
        public Builder modelClientConfig(ModelClientConfig modelClientConfig) {
            this.modelClientConfig = modelClientConfig;
            return this;
        }
        /**
         * Set the per-request model config directly.
         * <p>
         * Mirrors agent-core-java's Lombok-generated {@code modelConfigObj} builder method.
         */
        public Builder modelConfigObj(ModelRequestConfig modelConfigObj) {
            this.modelConfigObj = modelConfigObj;
            return this;
        }
        public Builder promptTemplateName(String name) { this.promptTemplateName = name; return this; }
        public Builder promptTemplate(List<Map<String, String>> promptTemplate) { this.promptTemplate = promptTemplate; return this; }
        public Builder maxIterations(int maxIterations) { this.maxIterations = maxIterations; return this; }
        public Builder contextProcessors(List<Object> contextProcessors) { this.contextProcessors = contextProcessors; return this; }
        public Builder customHeaders(Map<String, Object> customHeaders) { this.customHeaders = customHeaders; return this; }
        public ReActAgentConfig build() { return new ReActAgentConfig(this); }
    }

    public ReActAgentConfig() {}

    private ReActAgentConfig(Builder b) {
        this.memScopeId = b.memScopeId;
        this.modelName = b.modelName;
        this.modelProvider = b.modelProvider;
        this.apiKey = b.apiKey;
        this.apiBase = b.apiBase;
        this.modelClientConfig = b.modelClientConfig;
        this.modelConfigObj = b.modelConfigObj;
        this.promptTemplateName = b.promptTemplateName;
        this.promptTemplate = b.promptTemplate;
        this.maxIterations = b.maxIterations;
        this.customHeaders = b.customHeaders;
        this.contextProcessors = b.contextProcessors;
        // Sync primitives from explicitly-set config objects for getter consistency
        // (mirrors agent-core-java's configure()-time merge of modelClientConfig).
        if (this.modelClientConfig != null) {
            this.modelProvider = this.modelClientConfig.getClientProvider();
            this.apiKey = this.modelClientConfig.getApiKey();
            this.apiBase = this.modelClientConfig.getApiBase();
        }
        if (this.modelConfigObj != null
                && this.modelConfigObj.getModelName() != null
                && !this.modelConfigObj.getModelName().isEmpty()) {
            this.modelName = this.modelConfigObj.getModelName();
        }
    }

    // ========== Chainable configuration methods ==========

    public ReActAgentConfig configureModel(String modelName) {
        this.modelName = modelName;
        return this;
    }

    public ReActAgentConfig configureModelProvider(String provider, String apiKey, String apiBase) {
        this.modelProvider = provider;
        this.apiKey = apiKey;
        this.apiBase = apiBase;
        return this;
    }

    public ReActAgentConfig configurePrompt(String promptName) {
        this.promptTemplateName = promptName;
        return this;
    }

    public ReActAgentConfig configurePromptTemplate(List<Map<String, String>> promptTemplate) {
        this.promptTemplate = promptTemplate;
        return this;
    }

    public ReActAgentConfig configureMemScope(String memScopeId) {
        this.memScopeId = memScopeId;
        return this;
    }

    public ReActAgentConfig configureMaxIterations(int maxIterations) {
        this.maxIterations = maxIterations;
        return this;
    }

    public ReActAgentConfig configureCustomHeaders(Map<String, ?> customHeaders) {
        this.customHeaders = customHeaders == null ? null : new LinkedHashMap<>(customHeaders);
        return this;
    }

    /**
     * Configure context processors (raw maps; converted to ProcessorSpec by the consumer).
     */
    public ReActAgentConfig configureContextProcessors(List<Object> contextProcessors) {
        this.contextProcessors = contextProcessors;
        return this;
    }

    /**
     * Configure model client - primary method used by jiuwen_sa_java.
     * Translates to the JNI Rust ReActAgentConfig JSON format.
     */
    public ReActAgentConfig configureModelClient(
            String provider,
            String apiKey,
            String apiBase,
            String modelName,
            boolean verifySsl) {
        this.modelProvider = provider;
        this.apiKey = apiKey;
        this.apiBase = apiBase;
        this.modelName = modelName;
        return this;
    }

    // ========== Getters ==========

    public String getMemScopeId() { return memScopeId; }
    public String getModelName() { return modelName; }

    /**
     * Return the connection-level model client config.
     * <p>
     * Mirrors agent-core-java's Lombok-generated getter for the
     * {@code modelClientConfig} field. When set explicitly via the builder, that
     * instance is returned as-is; otherwise it is materialized on demand from the
     * primitive fields so the thin-delegator {@code Model} can be constructed.
     * {@code client_id} is synthesized (as in {@link #toConfigMap()}) because
     * Rust's {@code ModelClientConfig} requires it.
     */
    public ModelClientConfig getModelClientConfig() {
        if (modelClientConfig != null) {
            return modelClientConfig;
        }
        return ModelClientConfig.builder()
                .clientId("sa_java_" + java.util.UUID.randomUUID())
                .clientProvider(modelProvider)
                .apiKey(apiKey)
                .apiBase(apiBase)
                .verifySsl(false)
                .build();
    }

    /**
     * Return the per-request model config.
     * <p>
     * Mirrors agent-core-java's Lombok-generated getter for the
     * {@code modelConfigObj} field. When set explicitly via the builder, that
     * instance is returned as-is; otherwise it is materialized from
     * {@code modelName}.
     */
    public ModelRequestConfig getModelConfigObj() {
        if (modelConfigObj != null) {
            return modelConfigObj;
        }
        return ModelRequestConfig.builder()
                .modelName(modelName)
                .build();
    }

    public String getModelProvider() { return modelProvider; }
    public String getApiKey() { return apiKey; }
    public String getApiBase() { return apiBase; }
    public String getPromptTemplateName() { return promptTemplateName; }
    public List<Map<String, String>> getPromptTemplate() { return promptTemplate; }
    public int getMaxIterations() { return maxIterations; }
    public Map<String, Object> getCustomHeaders() { return customHeaders; }

    /**
     * Context processors declared on this config (raw maps - converted to
     * {@link com.openjiuwen.core.context.ContextEngine.ProcessorSpec} by the
     * consumer, e.g. {@code ReactLoop}). Mirrors agent-core-java's
     * Lombok-generated getter for the {@code contextProcessors} field.
     */
    public List<Object> getContextProcessors() { return contextProcessors; }

    /** Sys-operation id (set by jiuwen_sa_java before configure). */
    public String getSysOperationId() { return sysOperationId; }
    public ReActAgentConfig setSysOperationId(String sysOperationId) {
        this.sysOperationId = sysOperationId;
        return this;
    }

    /**
     * Convert to JSON map for JNI config serialization.
     */
    public Map<String, Object> toConfigMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("model_provider", modelProvider);
        map.put("api_key", apiKey);
        map.put("api_base", apiBase);
        map.put("model_name", modelName);
        map.put("max_iterations", maxIterations);
        map.put("prompt_template", promptTemplate);
        map.put("mem_scope_id", memScopeId);
        if (customHeaders != null) {
            map.put("custom_headers", customHeaders);
        }

        // Build model_client_config for JNI Rust side.
        // NOTE: client_id is required by Rust's ModelClientConfig (no serde default)
        // - without it serde_json::from_str fails and configure() silently no-ops,
        // then invoke/streamCb fails with "model_client_config is required".
        // When a ModelClientConfig was set explicitly via the builder, propagate its
        // fields (preserving its client_id/verify_ssl); otherwise synthesize from
        // the primitive fields.
        Map<String, Object> mccMap = new LinkedHashMap<>();
        if (modelClientConfig != null) {
            mccMap.put("client_id", modelClientConfig.getClientId());
            mccMap.put("client_provider", modelClientConfig.getClientProvider());
            mccMap.put("api_key", modelClientConfig.getApiKey());
            mccMap.put("api_base", modelClientConfig.getApiBase());
            mccMap.put("verify_ssl", modelClientConfig.isVerifySsl());
        } else {
            mccMap.put("client_id", "sa_java_" + java.util.UUID.randomUUID());
            mccMap.put("client_provider", modelProvider);
            mccMap.put("api_key", apiKey);
            mccMap.put("api_base", apiBase);
            mccMap.put("verify_ssl", false);
        }
        map.put("model_client_config", mccMap);

        Map<String, Object> mrocMap = new LinkedHashMap<>();
        mrocMap.put("model_name", modelConfigObj != null ? modelConfigObj.getModelName() : modelName);
        map.put("model_config_obj", mrocMap);

        return map;
    }
}
