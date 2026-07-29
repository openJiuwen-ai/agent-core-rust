/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.runner;

import com.openjiuwen.core.duplexagent.async.api.McpPendingInputSnapshot;
import com.openjiuwen.core.duplexagent.async.input.McpInputRespJsonUtil;
import com.openjiuwen.core.foundation.tool.mcp.task.McpElicitSupport;
import io.modelcontextprotocol.spec.McpSchema;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Customizable LLM prompts for MCP async task lifecycle rounds.
 * <p>
 * Covers terminal rounds ({@link McpAsyncTaskContext#complete} /
 * {@link McpAsyncTaskContext#cancelled}) and {@code input_required} collection
 * ({@link #buildInputRequiredPrompt} / {@link #buildInputRequiredPathBPrompt}).
 * <p>
 * Templates use placeholders such as {@code {result}}, {@code {reason}},
 * {@code {message}}, {@code {json_example}}, {@code {tool_name}}, and
 * {@code {args_example}}. Register via
 * {@link com.openjiuwen.core.duplexagent.DuplexAbilityManager#setMcpAsyncTaskPrompts}
 * or pass {@link com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts#MCP_ASYNC_TASK_PROMPTS_KWARG}
 * in tool kwargs.
 */
public class McpAsyncTaskPrompts {

    /** Default instance used when no custom prompts are configured. */
    public static final McpAsyncTaskPrompts DEFAULT = new McpAsyncTaskPrompts();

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

    public McpAsyncTaskPrompts setCompleteTemplate(String completeTemplate) {
        if (completeTemplate == null || completeTemplate.isBlank()) {
            throw new IllegalArgumentException("completeTemplate must not be blank");
        }
        this.completeTemplate = completeTemplate;
        return this;
    }

    public String getCancelledTemplate() {
        return cancelledTemplate;
    }

    public McpAsyncTaskPrompts setCancelledTemplate(String cancelledTemplate) {
        if (cancelledTemplate == null || cancelledTemplate.isBlank()) {
            throw new IllegalArgumentException("cancelledTemplate must not be blank");
        }
        this.cancelledTemplate = cancelledTemplate;
        return this;
    }

    public String getFailedTemplate() {
        return failedTemplate;
    }

    public McpAsyncTaskPrompts setFailedTemplate(String failedTemplate) {
        if (failedTemplate == null || failedTemplate.isBlank()) {
            throw new IllegalArgumentException("failedTemplate must not be blank");
        }
        this.failedTemplate = failedTemplate;
        return this;
    }

    public String getInputRequiredTemplate() {
        return inputRequiredTemplate;
    }

    public McpAsyncTaskPrompts setInputRequiredTemplate(String inputRequiredTemplate) {
        if (inputRequiredTemplate == null || inputRequiredTemplate.isBlank()) {
            throw new IllegalArgumentException("inputRequiredTemplate must not be blank");
        }
        this.inputRequiredTemplate = inputRequiredTemplate;
        return this;
    }

    public String getInputRequiredPathBTemplate() {
        return inputRequiredPathBTemplate;
    }

    public McpAsyncTaskPrompts setInputRequiredPathBTemplate(String inputRequiredPathBTemplate) {
        if (inputRequiredPathBTemplate == null || inputRequiredPathBTemplate.isBlank()) {
            throw new IllegalArgumentException("inputRequiredPathBTemplate must not be blank");
        }
        this.inputRequiredPathBTemplate = inputRequiredPathBTemplate;
        return this;
    }

    public String getDelegateResumeHintTemplate() {
        return delegateResumeHintTemplate;
    }

    public McpAsyncTaskPrompts setDelegateResumeHintTemplate(String delegateResumeHintTemplate) {
        if (delegateResumeHintTemplate == null || delegateResumeHintTemplate.isBlank()) {
            throw new IllegalArgumentException("delegateResumeHintTemplate must not be blank");
        }
        this.delegateResumeHintTemplate = delegateResumeHintTemplate;
        return this;
    }

    public String buildDelegateResumeHint(McpPendingInputSnapshot snapshot) {
        if (snapshot == null) {
            return "";
        }
        Map<String, String> placeholders = new LinkedHashMap<>();
        placeholders.put("{mcp_task_id}", safe(snapshot.mcpTaskId()));
        placeholders.put("{correlation_id}", safe(snapshot.correlationId()));
        placeholders.put("{example_content_json}", safe(snapshot.exampleContentJson()));
        return applyPlaceholders(delegateResumeHintTemplate, placeholders);
    }

    public String buildCompletePrompt(String resultText) {
        return applyPlaceholders(completeTemplate, Map.of("{result}", safe(resultText)));
    }

    public String buildCancelledPrompt(String reasonText) {
        return applyPlaceholders(cancelledTemplate, Map.of("{reason}", safe(reasonText)));
    }

    public String buildFailedPrompt(String reasonText) {
        return applyPlaceholders(failedTemplate, Map.of("{reason}", safe(reasonText)));
    }

    /**
     * Path A: pseudo-user event — LLM outputs text JSON {@code input_resp}.
     */
    public String buildInputRequiredPrompt(
            McpSchema.ElicitRequest req,
            String mcpTaskId,
            String correlationId) {
        String message = resolveMessage(req);
        String jsonExample = buildInputRespJsonExample(req, mcpTaskId, correlationId);
        Map<String, String> placeholders = new LinkedHashMap<>();
        placeholders.put("{message}", message);
        placeholders.put("{json_example}", jsonExample);
        return applyPlaceholders(inputRequiredTemplate, placeholders);
    }

    /**
     * Path B: pseudo-user event — LLM tool-calls with {@code input_resp} in arguments.
     */
    public String buildInputRequiredPathBPrompt(
            McpSchema.ElicitRequest req,
            String mcpTaskId,
            String correlationId,
            String toolName) {
        String message = resolveMessage(req);
        String safeToolName = toolName != null && !toolName.isBlank() ? toolName : "uiagent_action";
        String argsExample = buildPathBArgsExample(req, mcpTaskId, correlationId, safeToolName);
        Map<String, String> placeholders = new LinkedHashMap<>();
        placeholders.put("{message}", message);
        placeholders.put("{tool_name}", safeToolName);
        placeholders.put("{args_example}", argsExample);
        return applyPlaceholders(inputRequiredPathBTemplate, placeholders);
    }

    private static String resolveMessage(McpSchema.ElicitRequest req) {
        return req != null && req.message() != null ? req.message() : "(无)";
    }

    private static Map<String, Object> resolveSchema(McpSchema.ElicitRequest req) {
        return McpElicitSupport.requestedSchema(req);
    }

    private static String buildInputRespJsonExample(
            McpSchema.ElicitRequest req,
            String mcpTaskId,
            String correlationId) {
        String exampleContent = McpInputRespJsonUtil.buildExampleContentJson(resolveSchema(req));
        return "{\n"
                + "  \"input_resp\": {\n"
                + "    \"mcp_task_id\": \"" + safe(mcpTaskId) + "\",\n"
                + "    \"correlation_id\": \"" + safe(correlationId) + "\",\n"
                + "    \"content\": " + exampleContent + "\n"
                + "  }\n"
                + "}";
    }

    private static String buildPathBArgsExample(
            McpSchema.ElicitRequest req,
            String mcpTaskId,
            String correlationId,
            String safeToolName) {
        String exampleContent = McpInputRespJsonUtil.buildExampleContentJson(resolveSchema(req));
        if ("uiagent_action".equals(safeToolName)) {
            return "{\n"
                    + "  \"actionInfo\": \"{\\\"input_resp\\\": {"
                    + "\\\"mcp_task_id\\\": \\\"" + safe(mcpTaskId) + "\\\", "
                    + "\\\"correlation_id\\\": \\\"" + safe(correlationId) + "\\\", "
                    + "\\\"content\\\": " + exampleContent.replace("\"", "\\\"") + "}}\"\n"
                    + "}";
        }
        if ("uiagent_sop".equals(safeToolName)) {
            return "{\n"
                    + "  \"sopInfo\": \"{\\\"input_resp\\\": {"
                    + "\\\"mcp_task_id\\\": \\\"" + safe(mcpTaskId) + "\\\", "
                    + "\\\"correlation_id\\\": \\\"" + safe(correlationId) + "\\\", "
                    + "\\\"content\\\": " + exampleContent.replace("\"", "\\\"") + "}}\"\n"
                    + "}";
        }
        return "{\n"
                + "  \"input_resp\": {\n"
                + "    \"mcp_task_id\": \"" + safe(mcpTaskId) + "\",\n"
                + "    \"correlation_id\": \"" + safe(correlationId) + "\",\n"
                + "    \"content\": " + exampleContent + "\n"
                + "  }\n"
                + "}";
    }

    private static String applyPlaceholders(String template, Map<String, String> placeholders) {
        String result = template;
        for (Map.Entry<String, String> entry : placeholders.entrySet()) {
            result = result.replace(entry.getKey(), safe(entry.getValue()));
        }
        return result;
    }

    private static String safe(String value) {
        return value != null ? value : "";
    }
}
