//
// Created by 18811 on 2026/6/4.
//

#ifndef BBPJIUWEN_LLM_MESSAGE_H
#define BBPJIUWEN_LLM_MESSAGE_H

#include <map>
#include <string>
#include <vector>

#include "../BaseModel.h"
#include <nlohmann/json.hpp>

using LlmMessageList = std::vector<std::shared_ptr<jiuwen::BaseMessage>>;

namespace llm {
// 定义Parameters结构体
struct Parameters {
    std::string type;
    std::map<std::string, std::string> properties;
    std::vector<std::string> required;
};

// 定义Function结构体
struct Function {
    std::string name;
    std::string description;
    Parameters parameters;
};

// AI消息块结构体，用于流式响应解析
struct AIMessageChunk {
    std::string content;
    std::vector<jiuwen::ToolCall> toolCalls;

    explicit AIMessageChunk(const std::string& content = "", const std::vector<jiuwen::ToolCall>& toolCalls = {})
        : content(content),
          toolCalls(toolCalls)
    {
    }

    // 合并两个消息块
    AIMessageChunk operator+(const AIMessageChunk& other) const
    {
        std::vector<jiuwen::ToolCall> combinedToolCalls = toolCalls;
        combinedToolCalls.insert(combinedToolCalls.end(), other.toolCalls.begin(), other.toolCalls.end());
        return AIMessageChunk(content + other.content, combinedToolCalls);
    }
};
} // namespace llm
#endif //BBPJIUWEN_LLM_MESSAGE_H
