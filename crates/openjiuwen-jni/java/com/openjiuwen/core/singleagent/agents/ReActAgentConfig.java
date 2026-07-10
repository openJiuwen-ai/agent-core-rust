/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent.agents;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * ReActAgent Configuration.
 * <p>
 * Mirrors agent-core-java's {@code ReActAgentConfig} with builder pattern
 * and chainable configuration methods.
 */
public class ReActAgentConfig {

    private String memScopeId = "";
    private String modelName = "";
    private String modelProvider = "openai";
    private String apiKey = "";
    private String apiBase = "";
    private String promptTemplateName = "";
    private List<Map<String, String>> promptTemplate = new ArrayList<>();
    private int maxIterations = 5;
    private Map<String, Object> customHeaders;
    /** Context processors declared as raw maps (converted to ProcessorSpec by the consumer). */
    private List<Object> contextProcessors;
    /** Sys-operation id — set by jiuwen_sa_java before configure() so lazyInitSkill builds the SkillManager. */
    private String sysOperationId;

    // ========== Builder ==========

    public static Builder builder() { return new Builder(); }

    public static class Builder {
        private String memScopeId = "";
        private String modelName = "";
        private String modelProvider = "openai";
        private String apiKey = "";
        private String apiBase = "";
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
        this.promptTemplateName = b.promptTemplateName;
        this.promptTemplate = b.promptTemplate;
        this.maxIterations = b.maxIterations;
        this.customHeaders = b.customHeaders;
        this.contextProcessors = b.contextProcessors;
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
     * Configure model client — primary method used by jiuwen_sa_java.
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
     * Build a {@link ModelClientConfig} from the configured provider/credentials.
     * <p>
     * Mirrors agent-core-java's Lombok-generated getter for the
     * {@code modelClientConfig} field; here it is materialized on demand from
     * the primitive fields so the thin-delegator {@code Model} can be
     * constructed. {@code client_id} is synthesized (as in {@link #toConfigMap()})
     * because Rust's {@code ModelClientConfig} requires it.
     */
    public ModelClientConfig getModelClientConfig() {
        return ModelClientConfig.builder()
                .clientId("sa_java_" + java.util.UUID.randomUUID())
                .clientProvider(modelProvider)
                .apiKey(apiKey)
                .apiBase(apiBase)
                .verifySsl(false)
                .build();
    }

    /**
     * Build a {@link ModelRequestConfig} from the configured model name.
     * Mirrors agent-core-java's Lombok-generated getter for the
     * {@code modelConfigObj} field.
     */
    public ModelRequestConfig getModelConfigObj() {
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
     * Context processors declared on this config (raw maps — converted to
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
        // — without it serde_json::from_str fails and configure() silently no-ops,
        // then invoke/streamCb fails with "model_client_config is required".
        Map<String, Object> modelClientConfig = new LinkedHashMap<>();
        modelClientConfig.put("client_id", "sa_java_" + java.util.UUID.randomUUID());
        modelClientConfig.put("client_provider", modelProvider);
        modelClientConfig.put("api_key", apiKey);
        modelClientConfig.put("api_base", apiBase);
        modelClientConfig.put("verify_ssl", false);
        map.put("model_client_config", modelClientConfig);

        Map<String, Object> modelConfigObj = new LinkedHashMap<>();
        modelConfigObj.put("model_name", modelName);
        map.put("model_config_obj", modelConfigObj);

        return map;
    }
}
