//
// Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
//

#ifndef JIUWEN_CORE_PROMPT_HOOK_H
#define JIUWEN_CORE_PROMPT_HOOK_H

#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include "llm/Message.h" // BaseModel + LlmMessageList

/**
 * PromptHook: 在 Planner 组装本次 LLM 请求消息后、发送前，
 * 允许外部向 messages 末尾临时追加消息（如屏幕观测）。
 *
 * 关键约束: hook 返回的消息只存在于本次请求的局部 messages 中，
 * 不写回 TaskContext 的 currentChat/chatHistory，每轮即抛即弃，
 * 避免会话历史无限膨胀。
 */
namespace jiuwen {

/**
 * Hook 接口: 默认注入，返回空列表表示本轮无内容。
 */
class PromptHook {
public:
    virtual ~PromptHook() = default;

    /**
     * 返回需要追加到本次 LLM 请求末尾的消息列表。
     * 返回空列表表示本轮不注入。
     * 实现方应保证: 此函数不抛异常（内部 catch），失败时返回空列表。
     *
     * @param requestId 当前请求的唯一标识（用于 trace 打点）
     */
    virtual LlmMessageList BuildExtraMessages(const std::string& requestId) = 0;
};

/**
 * 全局注册表: 线程安全，进程级单例。
 * RegisterAllTvGuiWorkflows 或类似初始化点调用 RegisterPromptHook。
 */
SET_VISIBLE void RegisterPromptHook(const std::shared_ptr<PromptHook> &hook);
SET_VISIBLE std::vector<std::shared_ptr<PromptHook>> GetPromptHooks();
SET_VISIBLE void ClearPromptHooks();

} // namespace jiuwen

#endif // JIUWEN_CORE_PROMPT_HOOK_H
