/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */

#ifndef JIUWEN_LITE_TOOL_H
#define JIUWEN_LITE_TOOL_H

#include <string>
#include <functional>
#include <tuple>
#include <unordered_map>
#include <vector>
#include "AgentStruct.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {

struct SET_VISIBLE ParametersSchema {
    std::string name;
    std::string description;
    std::string param;
    bool isRequired;
};

struct SET_VISIBLE ToolInfo {
    std::string name;
    std::string description;
    // 结构化参数定义，可从 parametersSchema.param 解析
    std::vector<std::tuple<std::string, std::string, std::string, bool>> params;
    // Agent 层扩展：输出参数定义
    std::unordered_map<std::string, AnyValue> outputParam;
    // 用于 API 序列化，param 可由 params 序列化得到
    ParametersSchema parametersSchema;

    // Convert to string for API documentation
    std::string toString() const
    {
        return "{\"name\":\"" + name + "\",\"description\":\"" + description +
               "\",\"parameters\":" + parametersSchema.param + "}";
    }

    static ToolInfo createToolInfo(
        const std::string& name, const std::string& description,
        const std::vector<std::tuple<std::string, std::string, std::string, bool>>& parameterDefinitions,
        const std::unordered_map<std::string, AnyValue>& outputParam = {});
};

class SET_VISIBLE Tool {
public:
    // 带参数的构造函数
    Tool(const ToolInfo& toolInfo) : toolInfo_(toolInfo)
    {
    }

    virtual ~Tool() = default;
    /* *
     * @brief 实现工具的function handler;
     * @param params: 该工具所需的参数
     * @return 该工具完成执行后的结果
     */
    virtual std::string invoke(const std::string& params) = 0;
    /* *
     * @brief 获取工具的名称
     * @return 工具的名称常量引用
     */
    const std::string& getToolName() const;
    /* *
     * @brief 获取工具的描述
     * @return 工具的描述信息常量引用
     */
    const std::string& getDescription() const;
    /* *
     * @brief 获取工具的完整信息
     * @return 包含名称、描述和参数定义的 ToolInfo 对象
     */
    ToolInfo getToolInfo() const;

    /* *
     * @brief 设置Agent ID（用于Interaction等需要会话上下文的场景）
     * @param agentId Agent标识符
     */
    void SetAgentId(const std::string& agentId);

    /* *
     * @brief 获取当前Agent ID
     * @return Agent标识符
     */
    const std::string& GetAgentId() const;

    /* *
     * @brief 工具内部等待用户输入（Interaction功能）
     * @param feedback 反馈信息
     * @param inputType 用户输入类型，默认为文本输入
     * @param timeoutMs 超时时间，默认为AGENTIO_DEFAULT_TIMEOUT_MS
     * @param options 可选的输入选项
     * @return 用户响应
     */
    jiuwen::UserResponse WaitForUserInput(const std::string& feedback,
                                          jiuwen::UserInputType inputType = jiuwen::UserInputType::TEXT,
                                          uint64_t timeoutMs = jiuwen::AGENTIO_DEFAULT_TIMEOUT_MS,
                                          const std::vector<std::string>& options = {});

protected:
    ToolInfo toolInfo_;
    std::string agentId_;
};
}  // namespace jiuwen
#endif  // JIUWEN_LITE_TOOL_H