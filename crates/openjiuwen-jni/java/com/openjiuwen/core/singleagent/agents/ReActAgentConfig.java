/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * JNI twin of gold ReActAgentConfig: gold fields/configure* semantics, plus
 * toConfigMap() / lazy ModelClientConfig materialization for the Rust bridge.
 */

package com.openjiuwen.core.singleagent.agents;

import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;

import com.fasterxml.jackson.annotation.JsonInclude;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * ReActAgent Configuration.
 * <p>
 * Field set and {@code configure*} methods mirror gold
 * {@code openjiuwen_src} {@code ReActAgentConfig}. Hand-written (no class-level
 * Lombok) so JNI can keep {@link #toConfigMap()} and lazy client materialization
 * for the Rust boundary.
 *
 * <p>{@code @JsonInclude(NON_NULL)} is a <b>JNI bridge requirement</b> (not in
 * gold): when this config is serialized (snake_case via
 * {@code DuplexReActAgent.SNAKE_MAPPER}) into Rust, null fields must be
 * <em>omitted</em>. Rust {@code ReActAgentConfig} uses {@code #[serde(default)]}
 * on every field, but serde {@code default} only applies to <em>missing</em>
 * keys — an explicit JSON {@code null} into a non-Option
 * {@code Vec<ProcessorSpec>} / nested struct fails the whole
 * {@code from_value}, which (via {@code .ok().unwrap_or_default()}) discards
 * {@code model_client_config} and trips {@code "model_client_config is required"}
 * at {@code ReactLoop} init. The mapper itself does not set NON_NULL inclusion,
 * so the annotation must stay on this type.
 */
@JsonInclude(JsonInclude.Include.NON_NULL)
public class ReActAgentConfig {

    private String memScopeId = "";
    private String modelName = "";
    private String modelProvider = "openai";
    private String apiKey = "";
    private String apiBase = "";
    private String promptTemplateName = "";
    private List<Map<String, String>> promptTemplate = new ArrayList<>();
    private String promptMode = "full";
    private Map<String, String> customHeaders;
    private int maxIterations = 5;
    private ModelClientConfig modelClientConfig;
    private ModelRequestConfig modelConfigObj;
    private String sysOperationId;
    private ContextEngineConfig contextEngineConfig = ContextEngineConfig.builder()
            .maxContextMessageNum(200)
            .defaultWindowRoundNum(10)
            .build();
    private List<Object> contextProcessors;

    // ========== Builder (Lombok-equivalent + JNI sync) ==========

    public static Builder builder() {
        return new Builder();
    }

    public static class Builder {
        private String memScopeId = "";
        private String modelName = "";
        private String modelProvider = "openai";
        private String apiKey = "";
        private String apiBase = "";
        private String promptTemplateName = "";
        private List<Map<String, String>> promptTemplate = new ArrayList<>();
        private String promptMode = "full";
        private Map<String, String> customHeaders;
        private int maxIterations = 5;
        private ModelClientConfig modelClientConfig;
        private ModelRequestConfig modelConfigObj;
        private String sysOperationId;
        private List<Object> contextProcessors;
        private ContextEngineConfig contextEngineConfig = ContextEngineConfig.builder()
                .maxContextMessageNum(200)
                .defaultWindowRoundNum(10)
                .build();

        public Builder memScopeId(String memScopeId) {
            this.memScopeId = memScopeId;
            return this;
        }

        public Builder modelName(String modelName) {
            this.modelName = modelName;
            return this;
        }

        public Builder modelProvider(String modelProvider) {
            this.modelProvider = modelProvider;
            return this;
        }

        public Builder apiKey(String apiKey) {
            this.apiKey = apiKey;
            return this;
        }

        public Builder apiBase(String apiBase) {
            this.apiBase = apiBase;
            return this;
        }

        public Builder promptTemplateName(String name) {
            this.promptTemplateName = name;
            return this;
        }

        public Builder promptTemplate(List<Map<String, String>> promptTemplate) {
            this.promptTemplate = promptTemplate;
            return this;
        }

        public Builder promptMode(String promptMode) {
            this.promptMode = promptMode;
            return this;
        }

        public Builder customHeaders(Map<String, String> customHeaders) {
            this.customHeaders = customHeaders;
            return this;
        }

        public Builder maxIterations(int maxIterations) {
            this.maxIterations = maxIterations;
            return this;
        }

        public Builder modelClientConfig(ModelClientConfig modelClientConfig) {
            this.modelClientConfig = modelClientConfig;
            return this;
        }

        public Builder modelConfigObj(ModelRequestConfig modelConfigObj) {
            this.modelConfigObj = modelConfigObj;
            return this;
        }

        public Builder sysOperationId(String sysOperationId) {
            this.sysOperationId = sysOperationId;
            return this;
        }

        public Builder contextProcessors(List<Object> contextProcessors) {
            this.contextProcessors = contextProcessors;
            return this;
        }

        public Builder contextEngineConfig(ContextEngineConfig contextEngineConfig) {
            this.contextEngineConfig = contextEngineConfig;
            return this;
        }

        public ReActAgentConfig build() {
            return new ReActAgentConfig(this);
        }
    }

    public ReActAgentConfig() {
    }

    private ReActAgentConfig(Builder b) {
        this.memScopeId = b.memScopeId;
        this.modelName = b.modelName;
        this.modelProvider = b.modelProvider;
        this.apiKey = b.apiKey;
        this.apiBase = b.apiBase;
        this.promptTemplateName = b.promptTemplateName;
        this.promptTemplate = b.promptTemplate;
        this.promptMode = b.promptMode != null ? b.promptMode : "full";
        this.customHeaders = b.customHeaders;
        this.maxIterations = b.maxIterations;
        this.modelClientConfig = b.modelClientConfig;
        this.modelConfigObj = b.modelConfigObj;
        this.sysOperationId = b.sysOperationId;
        this.contextProcessors = b.contextProcessors;
        this.contextEngineConfig = b.contextEngineConfig != null
                ? b.contextEngineConfig
                : ContextEngineConfig.builder()
                        .maxContextMessageNum(200)
                        .defaultWindowRoundNum(10)
                        .build();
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

    // ========== Chainable configuration methods (gold) ==========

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

    public ReActAgentConfig configureContextEngine(
            Integer maxContextMessageNum,
            Integer defaultWindowRoundNum,
            boolean enableReload
    ) {
        this.contextEngineConfig = ContextEngineConfig.builder()
                .maxContextMessageNum(maxContextMessageNum != null ? maxContextMessageNum : 200)
                .defaultWindowRoundNum(defaultWindowRoundNum != null ? defaultWindowRoundNum : 10)
                .enableReload(enableReload)
                .build();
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

    public ReActAgentConfig configureModelClient(
            String provider,
            String apiKey,
            String apiBase,
            String modelName,
            boolean verifySsl
    ) {
        return configureModelClient(provider, apiKey, apiBase, modelName, verifySsl, null, null);
    }

    public ReActAgentConfig configureModelClient(
            String provider,
            String apiKey,
            String apiBase,
            String modelName,
            boolean verifySsl,
            String sslCert,
            Map<String, String> headers
    ) {
        this.modelProvider = provider;
        this.apiKey = apiKey;
        this.apiBase = apiBase;
        this.modelName = modelName;
        Map<String, String> effectiveHeaders = mergeHeaders(this.customHeaders, headers);

        this.modelClientConfig = ModelClientConfig.builder()
                .clientProvider(provider)
                .apiKey(apiKey)
                .apiBase(apiBase)
                .verifySsl(verifySsl)
                .sslCert(sslCert)
                .headers(effectiveHeaders)
                .build();

        if (this.modelConfigObj == null) {
            this.modelConfigObj = ModelRequestConfig.builder()
                    .modelName(modelName)
                    .build();
        } else {
            this.modelConfigObj.setModelName(modelName);
        }
        return this;
    }

    public ReActAgentConfig configureCustomHeaders(Map<String, ?> customHeaders) {
        this.customHeaders = normalizeHeaders(customHeaders);
        if (this.modelClientConfig != null) {
            this.modelClientConfig = ModelClientConfig.builder()
                    .clientId(this.modelClientConfig.getClientId())
                    .clientProvider(this.modelClientConfig.getClientProvider())
                    .apiKey(this.modelClientConfig.getApiKey())
                    .apiBase(this.modelClientConfig.getApiBase())
                    .timeout(this.modelClientConfig.getTimeout())
                    .maxRetries(this.modelClientConfig.getMaxRetries())
                    .verifySsl(this.modelClientConfig.isVerifySsl())
                    .sslCert(this.modelClientConfig.getSslCert())
                    .headers(mergeHeaders(this.modelClientConfig.getHeaders(), this.customHeaders))
                    .build();
        }
        return this;
    }

    public ReActAgentConfig configureContextProcessors(List<Object> processors) {
        this.contextProcessors = processors;
        return this;
    }

    private Map<String, String> mergeHeaders(Map<String, ?> base, Map<String, ?> overlay) {
        Map<String, String> merged = new LinkedHashMap<>();
        merged.putAll(normalizeHeaders(base));
        merged.putAll(normalizeHeaders(overlay));
        return merged;
    }

    private Map<String, String> normalizeHeaders(Map<String, ?> headers) {
        Map<String, String> normalized = new LinkedHashMap<>();
        if (headers == null) {
            return normalized;
        }
        for (Map.Entry<String, ?> entry : headers.entrySet()) {
            if (entry.getKey() == null || entry.getValue() == null) {
                continue;
            }
            normalized.put(entry.getKey(), String.valueOf(entry.getValue()));
        }
        return normalized;
    }

    // ========== Getters / JNI extras ==========

    public String getMemScopeId() {
        return memScopeId;
    }

    public String getModelName() {
        return modelName;
    }

    public String getModelProvider() {
        return modelProvider;
    }

    public String getApiKey() {
        return apiKey;
    }

    public String getApiBase() {
        return apiBase;
    }

    public String getPromptTemplateName() {
        return promptTemplateName;
    }

    public List<Map<String, String>> getPromptTemplate() {
        return promptTemplate;
    }

    public String getPromptMode() {
        return promptMode;
    }

    public void setPromptMode(String promptMode) {
        this.promptMode = promptMode != null ? promptMode : "full";
    }

    public Map<String, String> getCustomHeaders() {
        return customHeaders;
    }

    public int getMaxIterations() {
        return maxIterations;
    }

    /**
     * When set via builder, returned as-is; otherwise materialized from
     * primitives so thin-delegator Model construction works. {@code client_id}
     * is synthesized (as in {@link #toConfigMap()}) because Rust requires it.
     */
    public ModelClientConfig getModelClientConfig() {
        if (modelClientConfig != null) {
            return modelClientConfig;
        }
        return ModelClientConfig.builder()
                .clientId("sa_java_" + UUID.randomUUID())
                .clientProvider(modelProvider)
                .apiKey(apiKey)
                .apiBase(apiBase)
                .verifySsl(false)
                .build();
    }

    public ModelRequestConfig getModelConfigObj() {
        if (modelConfigObj != null) {
            return modelConfigObj;
        }
        return ModelRequestConfig.builder()
                .modelName(modelName)
                .build();
    }

    public String getSysOperationId() {
        return sysOperationId;
    }

    public ReActAgentConfig setSysOperationId(String sysOperationId) {
        this.sysOperationId = sysOperationId;
        return this;
    }

    public ContextEngineConfig getContextEngineConfig() {
        return contextEngineConfig;
    }

    public List<Object> getContextProcessors() {
        return contextProcessors;
    }

    /**
     * Convert to JSON map for JNI config serialization (Rust serde).
     * JNI-only bridge helper — not present on gold.
     */
    public Map<String, Object> toConfigMap() {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("model_provider", modelProvider);
        map.put("api_key", apiKey);
        map.put("api_base", apiBase);
        map.put("model_name", modelName);
        map.put("max_iterations", maxIterations);
        map.put("prompt_template", promptTemplate);
        map.put("prompt_mode", promptMode);
        map.put("mem_scope_id", memScopeId);
        if (customHeaders != null) {
            map.put("custom_headers", customHeaders);
        }

        Map<String, Object> mccMap = new LinkedHashMap<>();
        if (modelClientConfig != null) {
            mccMap.put("client_id", modelClientConfig.getClientId());
            mccMap.put("client_provider", modelClientConfig.getClientProvider());
            mccMap.put("api_key", modelClientConfig.getApiKey());
            mccMap.put("api_base", modelClientConfig.getApiBase());
            mccMap.put("verify_ssl", modelClientConfig.isVerifySsl());
            if (modelClientConfig.getHeaders() != null && !modelClientConfig.getHeaders().isEmpty()) {
                mccMap.put("headers", modelClientConfig.getHeaders());
            }
        } else {
            mccMap.put("client_id", "sa_java_" + UUID.randomUUID());
            mccMap.put("client_provider", modelProvider);
            mccMap.put("api_key", apiKey);
            mccMap.put("api_base", apiBase);
            mccMap.put("verify_ssl", false);
        }
        map.put("model_client_config", mccMap);

        Map<String, Object> mrocMap = new LinkedHashMap<>();
        mrocMap.put("model_name", modelConfigObj != null ? modelConfigObj.getModelName() : modelName);
        map.put("model_config_obj", mrocMap);

        if (contextEngineConfig != null) {
            Map<String, Object> cecMap = new LinkedHashMap<>();
            cecMap.put("max_context_message_num", contextEngineConfig.getMaxContextMessageNum());
            cecMap.put("default_window_round_num", contextEngineConfig.getDefaultWindowRoundNum());
            cecMap.put("default_window_message_num", contextEngineConfig.getDefaultWindowMessageNum());
            cecMap.put("enable_reload", contextEngineConfig.isEnableReload());
            cecMap.put("enable_kv_cache_release", contextEngineConfig.isEnableKvCacheRelease());
            cecMap.put("enable_tiktoken_counter", contextEngineConfig.isTiktokenCounterEnabled());
            if (contextEngineConfig.getContextWindowTokens() != null) {
                cecMap.put("context_window_tokens", contextEngineConfig.getContextWindowTokens());
            }
            if (contextEngineConfig.getModelName() != null) {
                cecMap.put("model_name", contextEngineConfig.getModelName());
            }
            if (contextEngineConfig.getModelContextWindowTokens() != null) {
                cecMap.put("model_context_window_tokens",
                        contextEngineConfig.getModelContextWindowTokens());
            }
            map.put("context_engine_config", cecMap);
        }

        return map;
    }
}
