/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * BaseMessage 家族非 inline 构造函数的 shim 实现。
 * 角色常量与原 jiuwen_core 保持一致（LLMConstant）：
 * ASSISTANT="assistant"，SYSTEM="system"，USER="user"，TOOL="tool"，空串=""。
 */
#include "BaseModel.h"

namespace jiuwen {
namespace {
inline constexpr const char* ROLE_ASSISTANT = "assistant";
inline constexpr const char* ROLE_SYSTEM = "system";
inline constexpr const char* ROLE_USER = "user";
inline constexpr const char* ROLE_TOOL = "tool";
inline constexpr const char* EMPTY_STRING = "";
} // namespace

BaseMessage::BaseMessage(const std::string& role, const std::string& content)
    : role(role), content(content)
{
}

SystemMessage::SystemMessage() : BaseMessage(ROLE_SYSTEM, EMPTY_STRING) {}

SystemMessage::SystemMessage(const std::string& content) : BaseMessage(ROLE_SYSTEM, content) {}

UserMessage::UserMessage() : BaseMessage(ROLE_USER, EMPTY_STRING) {}

UserMessage::UserMessage(const std::string& content) : BaseMessage(ROLE_USER, content) {}

UserMessage::UserMessage(const std::string& content,
                         const std::vector<std::shared_ptr<MultimodalFile>>& multimodalFiles)
    : BaseMessage(ROLE_USER, content), multimodalFiles(multimodalFiles)
{
}

ToolCallMessage::ToolCallMessage() : BaseMessage(ROLE_ASSISTANT, EMPTY_STRING) {}

ToolResultMessage::ToolResultMessage(const std::string& name, const std::string& toolCallId,
                                     const std::string& content)
    : BaseMessage(ROLE_TOOL, content), name(name), toolCallId(toolCallId)
{
}

} // namespace jiuwen
