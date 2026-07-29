/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

/**
 * Application-customizable LLM prompt templates for MCP async task lifecycle rounds.
 * <p>
 * Register via {@link com.openjiuwen.core.duplexagent.DuplexAbilityManager#setMcpAsyncTaskPromptConfig}
 * or pass {@link McpAsyncTaskContracts#MCP_ASYNC_TASK_PROMPTS_KWARG} in tool kwargs.
 * Prompt assembly ({@code buildXxx}) is handled by runner-internal
 * {@link com.openjiuwen.core.duplexagent.async.runner.McpAsyncTaskPromptBuilder}.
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

    public static final String DEFAULT_INPUT_REQUIRED_TEMPLATE =
            "MCP 任务需要补充输入。请求说明: {message}"
                    + "\n\n你必须只输出一段 JSON，根对象必须包含 input_resp 字段。"
                    + "禁止调用任何工具。"
                    + "\n\nJSON 格式示例:\n"
                    + "{json_example}";

    public static final String DEFAULT_INPUT_REQUIRED_PATH_B_TEMPLATE =
            "MCP 任务需要补充输入。请求说明: {message}"
                    + "\n\n你必须调用工具 \"{tool_name}\"，arguments 必须包含 input_resp（可放在 actionInfo/sopInfo JSON 字符串内）。"
                    + "禁止仅输出纯文本 JSON，必须通过 tool 调用提交。"
                    + "\n\narguments 格式示例:\n"
                    + "{args_example}";

    public static final String DEFAULT_DELEGATE_RESUME_HINT_TEMPLATE =
            "当前有 MCP 任务等待用户补充输入。请判断用户本轮消息是「续答挂起问题」还是「全新意图」："
                    + "\n挂起任务：mcp_task_id={mcp_task_id}，correlation_id={correlation_id}"
                    + "\nPath C 示例：submit_mcp_input_resp(mcp_task_id=\"{mcp_task_id}\", text=\"<用户回复>\")"
                    + "\nPath A 示例："
                    + "\n{\"input_resp\":{\"mcp_task_id\":\"{mcp_task_id}\",\"correlation_id\":\"{correlation_id}\",\"content\":{example_content_json}}}";

    private String completeTemplate = DEFAULT_COMPLETE_TEMPLATE;
    private String cancelledTemplate = DEFAULT_CANCELLED_TEMPLATE;
    private String failedTemplate = DEFAULT_FAILED_TEMPLATE;
    private String inputRequiredTemplate = DEFAULT_INPUT_REQUIRED_TEMPLATE;
    private String inputRequiredPathBTemplate = DEFAULT_INPUT_REQUIRED_PATH_B_TEMPLATE;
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

    public String getInputRequiredTemplate() {
        return inputRequiredTemplate;
    }

    public McpAsyncTaskPromptConfig setInputRequiredTemplate(String inputRequiredTemplate) {
        if (inputRequiredTemplate == null || inputRequiredTemplate.isBlank()) {
            throw new IllegalArgumentException("inputRequiredTemplate must not be blank");
        }
        this.inputRequiredTemplate = inputRequiredTemplate;
        return this;
    }

    public String getInputRequiredPathBTemplate() {
        return inputRequiredPathBTemplate;
    }

    public McpAsyncTaskPromptConfig setInputRequiredPathBTemplate(String inputRequiredPathBTemplate) {
        if (inputRequiredPathBTemplate == null || inputRequiredPathBTemplate.isBlank()) {
            throw new IllegalArgumentException("inputRequiredPathBTemplate must not be blank");
        }
        this.inputRequiredPathBTemplate = inputRequiredPathBTemplate;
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
