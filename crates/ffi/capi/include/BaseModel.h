//
// Created by 18811 on 2026/6/4.
//
#ifndef BBPJIUWEN_BASEMODEL_H
#define BBPJIUWEN_BASEMODEL_H

#include <string>
#include <map>
#include <functional>
#include <memory>
#include "AgentStruct.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif //BBPJIUWEN_BASEMODEL_H

namespace jiuwen {

enum class MessageType {
    BASE,
    SYSTEM,
    USER,
    TOOL_CALL,
    TOOL_RESULT,
    AI
};

enum class InferenceType {
    // 使用llm进行普通推理
    CHAT,
    // 使用llm进行toolCall
    TOOLCALL,
};

/**
 * 大模型消息基类
 */
struct SET_VISIBLE BaseMessage {
    std::string role;
    std::string content;
    BaseMessage() = default;
    BaseMessage(const std::string& role, const std::string& content);
    virtual ~BaseMessage() = default;
    virtual MessageType GetType() const { return MessageType::BASE; }
};

/**
 * 系统提示词消息
 */
struct SET_VISIBLE SystemMessage : public BaseMessage {
    SystemMessage();
    explicit SystemMessage(const std::string& content);
    MessageType GetType() const override { return MessageType::SYSTEM; }
};

/**
 * 角色为user的消息
 */
struct SET_VISIBLE UserMessage : public BaseMessage {
    std::vector<std::shared_ptr<MultimodalFile>> multimodalFiles; // 承载多模态数据
    UserMessage();
    explicit UserMessage(const std::string& content);
    UserMessage(const std::string& content, const std::vector<std::shared_ptr<MultimodalFile>>& multimodalFiles);
    MessageType GetType() const override { return MessageType::USER; }
};

 struct SET_VISIBLE ToolUsage {
     std::string name; // 工具名称
     std::string arguments; // 入参
     std::string id; // 调用ID
 };

struct SET_VISIBLE ToolCallMessage : public BaseMessage {
    std::string reasoningContent;
    std::vector<ToolUsage> toolCalls;
    ToolCallMessage();
    MessageType GetType() const override { return MessageType::TOOL_CALL; }
};

struct SET_VISIBLE ToolResultMessage : public BaseMessage {
    std::string name; // 工具名称
    std::string toolCallId; // 工具调用ID
    ToolResultMessage(const std::string& name, const std::string& toolCallId, const std::string& content);
    MessageType GetType() const override { return MessageType::TOOL_RESULT; }
};

struct SET_VISIBLE FunctionInfo {
    std::string name;
    std::string arguments;
};

// 定义ToolCall结构体
struct SET_VISIBLE ToolCall {
    std::map<std::string, std::string> args = {};
    std::string id;
    int index = -1; // 默认为-1, 表示未初始化
    std::string type; // 默认为空字符串
    FunctionInfo function = FunctionInfo();
};

// 定义UsageMetadata结构体
struct SET_VISIBLE UsageMetadata {
    int code = -1; // 状态码：0表示成功，非0表示失败（默认-1表示初始/未知错误）
    std::string errmsg = "Model request exception, please try again"; // 错误信息描述
    std::string prompt = ""; // 输入的提示词内容
    std::string taskId = ""; // 任务唯一标识ID
    std::string modelName = ""; // 使用的模型名称
    std::string finishReason = ""; // 生成结束的原因（如stop, length等）
    float totalLatency = 0.0f; // 请求总延迟（单位：毫秒）
    std::map<std::string, std::string> modelStats; // 模型相关的其他统计信息
    std::string firstTokenTime = ""; // 首个Token生成的时刻
    std::string requestStartTime = ""; // 请求开始的时刻
    // Token 使用情况
    int promptTokens = 0; // 输入Prompt消耗的Token数量
    int completionTokens = 0; // 生成内容消耗的Token数量
    int totalTokens = 0; // 总Token消耗数量
    std::string costTime = ""; // 耗时描述字符串
};

// 定义AIMessage结构体
struct SET_VISIBLE AIMessage : public BaseMessage {
    AIMessage()
    {
        role = "assistant";
    }
    explicit AIMessage(const std::string& content)
    {
        role = "assistant";
        this->content = content;
    }
    MessageType GetType() const override { return MessageType::AI; }
    std::vector<ToolCall> toolCalls;
    std::optional<UsageMetadata> usageMetadata;
    std::string rawContent;
    std::string reasonContent;
    std::string errorMsg; // 模型错误信息
};

class SET_VISIBLE BaseModel {
public:
    explicit BaseModel(const jiuwen::ModelConfig& modelConf)
        : apiKey_(modelConf.apiKey),
          baseUrl_(modelConf.apiBase),
          modelConfig_(modelConf.conf)
    {
    }

    virtual ~BaseModel() = default;

    /**
     * @brief 统一调用大模型接口（包含 Format、LLMCall、ParseResponse 三个步骤）
     * @param content 包含消息历史和配置参数的上下文
     * @param callback 流式回调函数（可选）
     * @return 解析后的AIMessage
     */

    virtual std::shared_ptr<jiuwen::AIMessage> Invoke(
        const std::map<std::string, jiuwen::AnyValue>& content,
        const std::function<void(const std::string&, int, jiuwen::StreamCode)>& callback) = 0;

    std::string apiKey_;
    std::string baseUrl_;
    std::map<std::string, jiuwen::AnyValue> modelConfig_;
    std::string modelName_;
};
} // namespace jiuwen

#endif  // JIUWEN_LITE_BASE_MODEL_H
