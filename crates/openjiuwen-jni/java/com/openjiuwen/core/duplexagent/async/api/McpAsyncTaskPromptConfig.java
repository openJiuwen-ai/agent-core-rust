/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

/**
 * Application-customizable LLM prompt templates for MCP async task lifecycle rounds.
 * <p>
 * Register via {@link com.openjiuwen.core.duplexagent.DuplexAbilityManager#setMcpAsyncTaskPromptConfig}
 * or pass {@link McpAsyncTaskContracts#MCP_ASYNC_TASK_PROMPTS_KWARG} in tool kwargs.
 * Prompt assembly is owned by the rust mcp.task path (Java runner removed).
 */
public class McpAsyncTaskPromptConfig {

    /** Default instance used when no custom prompts are configured. */
    public static final McpAsyncTaskPromptConfig DEFAULT = new McpAsyncTaskPromptConfig();

    public static final String DEFAULT_COMPLETE_TEMPLATE =
            "MCP 异步任务已完成，结果如下，请据此给出最终回复。不要调用任何工具，直接给出回复。\n结果: {result}";

    public static final String DEFAULT_CANCELLED_TEMPLATE =
            "MCP 异步任务已被取消，原因如下，请据此告知用户。不要调用任何工具，直接给出回复。\n原因: {reason}";

    public static final String DEFAULT_FAILED_TEMPLATE =
            "MCP 异步任务执行失败，原因如下，请据此告知用户。不要调用任何工具，直接给出回复。\n原因: {reason}";

    public static final String DEFAULT_DELEGATE_RESUME_HINT_TEMPLATE =
            "当前有 MCP 任务等待用户补充输入。请判断用户本轮消息是「续答挂起问题」还是「全新意图」："
                    + "\n挂起任务：mcp_task_id={mcp_task_id}，correlation_id={correlation_id}"
                    + "\n问句：{message}"
                    + "\nrequestedSchema：\n{requested_schema_json}"
                    + "\n续答必须调用："
                    + "\nsubmit_mcp_input_resp(content={example_content_json})"
                    + "\ncontent 必须符合 requestedSchema（类型、必填字段、字段数量）；禁止只传用户原话字符串。";

    private String completeTemplate = DEFAULT_COMPLETE_TEMPLATE;
    private String cancelledTemplate = DEFAULT_CANCELLED_TEMPLATE;
    private String failedTemplate = DEFAULT_FAILED_TEMPLATE;
    private String delegateResumeHintTemplate = DEFAULT_DELEGATE_RESUME_HINT_TEMPLATE;

    public String getCompleteTemplate() {
        return completeTemplate;
    }

    public McpAsyncTaskPromptConfig setCompleteTemplate(String completeTemplate) {
        if (completeTemplate == null || completeTemplate.isBlank()) {
            throw new IllegalArgumentException("completeTemplate must not be blank");
        }
        this.completeTemplate = completeTemplate;
        return this;
    }

    public String getCancelledTemplate() {
        return cancelledTemplate;
    }

    public McpAsyncTaskPromptConfig setCancelledTemplate(String cancelledTemplate) {
        if (cancelledTemplate == null || cancelledTemplate.isBlank()) {
            throw new IllegalArgumentException("cancelledTemplate must not be blank");
        }
        this.cancelledTemplate = cancelledTemplate;
        return this;
    }

    public String getFailedTemplate() {
        return failedTemplate;
    }

    public McpAsyncTaskPromptConfig setFailedTemplate(String failedTemplate) {
        if (failedTemplate == null || failedTemplate.isBlank()) {
            throw new IllegalArgumentException("failedTemplate must not be blank");
        }
        this.failedTemplate = failedTemplate;
        return this;
    }

    public String getDelegateResumeHintTemplate() {
        return delegateResumeHintTemplate;
    }

    public McpAsyncTaskPromptConfig setDelegateResumeHintTemplate(String delegateResumeHintTemplate) {
        if (delegateResumeHintTemplate == null || delegateResumeHintTemplate.isBlank()) {
            throw new IllegalArgumentException("delegateResumeHintTemplate must not be blank");
        }
        this.delegateResumeHintTemplate = delegateResumeHintTemplate;
        return this;
    }
}
