/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.runner;

import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskPromptConfig;
import com.openjiuwen.core.duplexagent.async.input.McpPendingInputSnapshot;
import com.openjiuwen.core.duplexagent.async.input.McpInputRespJsonUtil;
import com.openjiuwen.core.foundation.tool.mcp.task.McpElicitSupport;
import io.modelcontextprotocol.spec.McpSchema;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Runner-internal prompt assembly for MCP async task lifecycle rounds.
 */
public final class McpAsyncTaskPromptBuilder {

    private McpAsyncTaskPromptBuilder() {
    }

    public static String buildDelegateResumeHint(
            McpAsyncTaskPromptConfig config,
            McpPendingInputSnapshot snapshot) {
        if (config == null || snapshot == null) {
            return "";
        }
        Map<String, String> placeholders = new LinkedHashMap<>();
        placeholders.put("{mcp_task_id}", safe(snapshot.mcpTaskId()));
        placeholders.put("{correlation_id}", safe(snapshot.correlationId()));
        placeholders.put("{example_content_json}", safe(snapshot.exampleContentJson()));
        return applyPlaceholders(config.getDelegateResumeHintTemplate(), placeholders);
    }

    public static String buildCompletePrompt(McpAsyncTaskPromptConfig config, String resultText) {
        if (config == null) {
            return "";
        }
        return applyPlaceholders(config.getCompleteTemplate(), Map.of("{result}", safe(resultText)));
    }

    public static String buildCancelledPrompt(McpAsyncTaskPromptConfig config, String reasonText) {
        if (config == null) {
            return "";
        }
        return applyPlaceholders(config.getCancelledTemplate(), Map.of("{reason}", safe(reasonText)));
    }

    public static String buildFailedPrompt(McpAsyncTaskPromptConfig config, String reasonText) {
        if (config == null) {
            return "";
        }
        return applyPlaceholders(config.getFailedTemplate(), Map.of("{reason}", safe(reasonText)));
    }

    /**
     * Path A: pseudo-user event — LLM outputs text JSON {@code input_resp}.
     */
    public static String buildInputRequiredPrompt(
            McpAsyncTaskPromptConfig config,
            McpSchema.ElicitRequest req,
            String mcpTaskId,
            String correlationId) {
        if (config == null) {
            return "";
        }
        String message = resolveMessage(req);
        String jsonExample = buildInputRespJsonExample(req, mcpTaskId, correlationId);
        Map<String, String> placeholders = new LinkedHashMap<>();
        placeholders.put("{message}", message);
        placeholders.put("{json_example}", jsonExample);
        return applyPlaceholders(config.getInputRequiredTemplate(), placeholders);
    }

    /**
     * Path B: pseudo-user event — LLM tool-calls with {@code input_resp} in arguments.
     */
    public static String buildInputRequiredPathBPrompt(
            McpAsyncTaskPromptConfig config,
            McpSchema.ElicitRequest req,
            String mcpTaskId,
            String correlationId,
            String toolName) {
        if (config == null) {
            return "";
        }
        String message = resolveMessage(req);
        String safeToolName = toolName != null && !toolName.isBlank() ? toolName : "uiagent_action";
        String argsExample = buildPathBArgsExample(req, mcpTaskId, correlationId, safeToolName);
        Map<String, String> placeholders = new LinkedHashMap<>();
        placeholders.put("{message}", message);
        placeholders.put("{tool_name}", safeToolName);
        placeholders.put("{args_example}", argsExample);
        return applyPlaceholders(config.getInputRequiredPathBTemplate(), placeholders);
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
