/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

import com.google.gson.Gson;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.SystemMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.singleagent.rail.ModelCallInputs;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Gson deserializes {@link ModelCallInputs#getMessages()} items as
 * {@code LinkedTreeMap} (list element type is {@code Object}). Demo
 * {@code ModelCallLoggingRail} only emits parser-stable
 * {@code #n:U|A|T|system:} lines for {@link BaseMessage} subtypes; maps fall
 * through to {@code String.valueOf(map)} → first-class HTML shows
 * {@code llmiterN-in (empty)}.
 *
 * <p>Re-hydrate each map into the matching message class so JNI rails match
 * in-process Java {@code ReactLoop} logging.
 */
final class ModelCallInputsHydrator {

    private ModelCallInputsHydrator() {
    }

    static ModelCallInputs hydrate(ModelCallInputs inputs, Gson gson) {
        if (inputs == null || gson == null) {
            return inputs;
        }
        List<Object> messages = inputs.getMessages();
        if (messages != null && !messages.isEmpty()) {
            List<Object> hydrated = new ArrayList<>(messages.size());
            for (Object item : messages) {
                hydrated.add(toMessage(item, gson));
            }
            inputs.setMessages(hydrated);
        }
        // AFTER_MODEL rails (AlignCockpitXmlToolCallsRail) require a real
        // AssistantMessage; Gson leaves Object-typed response as LinkedTreeMap.
        Object response = inputs.getResponse();
        if (response != null && !(response instanceof AssistantMessage)) {
            Object asMsg = toMessage(response, gson);
            if (asMsg instanceof AssistantMessage am) {
                inputs.setResponse(am);
            } else if (response instanceof Map<?, ?> map) {
                try {
                    inputs.setResponse(gson.fromJson(gson.toJson(map), AssistantMessage.class));
                } catch (RuntimeException e) {
                    System.err.println("ModelCallInputsHydrator: response hydrate failed: "
                            + e.getMessage());
                }
            }
        }
        return inputs;
    }

    /**
     * Hydrate a raw rust messages JSON array into typed {@link BaseMessage}
     * subtypes. Used for the transcript snapshot that backs
     * {@code ctx.getContext()} on the JNI path: navi rails test messages with
     * {@code instanceof ToolMessage} / {@code instanceof AssistantMessage}, so a
     * list of {@code LinkedTreeMap} would read as an empty transcript.
     */
    static List<BaseMessage> hydrateMessages(String messagesJson, Gson gson) {
        List<BaseMessage> result = new ArrayList<>();
        if (messagesJson == null || messagesJson.isBlank() || "null".equals(messagesJson)
                || gson == null) {
            return result;
        }
        List<?> raw = gson.fromJson(messagesJson, List.class);
        if (raw == null) {
            return result;
        }
        for (Object item : raw) {
            Object hydrated = toMessage(item, gson);
            if (hydrated instanceof BaseMessage message) {
                result.add(message);
            }
        }
        return result;
    }

    private static Object toMessage(Object item, Gson gson) {
        if (item instanceof BaseMessage) {
            return item;
        }
        if (!(item instanceof Map<?, ?> map)) {
            return item;
        }
        Object roleObj = map.get("role");
        String role = roleObj == null ? "" : String.valueOf(roleObj);
        String json = gson.toJson(map);
        try {
            return switch (role) {
                case "assistant" -> gson.fromJson(json, AssistantMessage.class);
                case "tool" -> gson.fromJson(json, ToolMessage.class);
                case "system" -> gson.fromJson(json, SystemMessage.class);
                case "user" -> gson.fromJson(json, UserMessage.class);
                default -> gson.fromJson(json, BaseMessage.class);
            };
        } catch (RuntimeException e) {
            System.err.println("ModelCallInputsHydrator: failed role=" + role
                    + " err=" + e.getMessage());
            return new BaseMessage(role, map.get("content"),
                    map.get("name") == null ? null : String.valueOf(map.get("name")),
                    null);
        }
    }
}
