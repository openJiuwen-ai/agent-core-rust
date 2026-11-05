/*
* Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
*/
#ifndef JIUWEN_LITE_AGENT_H
#define JIUWEN_LITE_AGENT_H

#include "AgentStruct.h"
#include "ErrorCode.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {

class AgentController;

class SET_VISIBLE Agent {
public:
    explicit Agent(const std::shared_ptr<AgentConfig>& config);

    /**
     * 执行接口：通过callback返回流式结果
     * @param message 请求消息
     * @param filter 流式数据过滤器
     * @param callback 流式数据回调函数
     * @return 任务执行状态
     */
    Response Invoke(const std::shared_ptr<Request>& message, const StreamFilter& filter,
                    const std::function<void(const std::shared_ptr<StreamData>&)>& callback) const;

    /** 本轮各次模型调用注入 user/assistant few-shot JSON 数组；不写入历史。 */
    Response InvokeWithContext(const std::shared_ptr<Request>& message, const StreamFilter& filter,
                    const std::function<void(const std::shared_ptr<StreamData>&)>& callback,
                    const std::string& messagesJson) const;

    /** 保存 Host 已执行的完整工具轮次；不调用模型或执行工具，返回提交结果 JSON。 */
    Response CommitExternalTurn(const std::string& sessionId, const std::string& turnJson) const;

    /**
     * 直接调用workflow
     * @param request 请求
     * @param filter 过滤流式输出
     * @param callback 流式回调
     * @return
     */
    Response InvokeWorkflow(const std::shared_ptr<WorkflowRequest>& request, const StreamFilter& filter,
                            const std::function<void(const std::shared_ptr<StreamData>&)>& callback) const;

    /**
     * 取消任务
     * @param sessionId
     * @param requestId
     * @return 取消是否成功
     */
    Response Cancel(const std::string& sessionId, const std::string& requestId) const;

    /**
     * @brief 添加工具列表
     * @param toolNames 待添加的工具名称列表
     * @return 添加成功返回true，失败返回false
     */
    ErrorCode AddTools(const std::vector<std::string>& toolNames);

    /**
     * @brief 添加工作流列表
     * @param workflowNames 待添加的工作流名称列表
     * @return 添加成功返回true，失败返回false
     */
    ErrorCode AddWorkflows(const std::vector<std::string>& workflowNames);

    /**
     * @brief 添加智能体列表
     * @param agentNames 待添加的智能体名称列表
     * @return 添加成功返回true，失败返回false
     */
    ErrorCode AddAgents(const std::vector<std::string>& agentNames);

    /**
     * 提交用户输入响应。
     */
    static ErrorCode SubmitUserInputResponse(const std::string& requestId, UserResponseType responseType,
                                             const std::string& userInput);

    /**
     * 删除记忆
     * @param sessionId
     * @param memoryType 删除的记忆类型
     * @param deleteMemoryMode 删除模式
     * @return 删除是否成功
     */
    ErrorCode DeleteMemory(const std::string& sessionId, MemoryType memoryType,
                           DeleteMemoryMode deleteMemoryMode) const;

private:
    std::shared_ptr<AgentController> agentController_;
};
}  // namespace jiuwen
#endif  // JIUWEN_LITE_AGENT_H
