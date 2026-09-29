/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * PromptHook 全局注册表：进程级 hook 列表 + 快照。
 * Agent 创建时（AgentController::EnsureAgent）为快照中的每个 hook 注册一个
 * capi before_model_call trampoline（追加消息到 messages 末尾）。
 * 之后新增的 hook 只影响之后创建的 Agent（README“已知折衷”）。
 */
#include "shim_detail.h"

namespace jiuwen {

namespace {
std::mutex& HookMutex()
{
    static std::mutex mutex;
    return mutex;
}

std::vector<std::shared_ptr<PromptHook>>& HookTable()
{
    static std::vector<std::shared_ptr<PromptHook>> hooks;
    return hooks;
}
} // namespace

void RegisterPromptHook(const std::shared_ptr<PromptHook>& hook)
{
    if (hook == nullptr) {
        return;
    }
    std::lock_guard<std::mutex> lock(HookMutex());
    HookTable().push_back(hook);
}

std::vector<std::shared_ptr<PromptHook>> GetPromptHooks()
{
    std::lock_guard<std::mutex> lock(HookMutex());
    return HookTable();
}

void ClearPromptHooks()
{
    std::lock_guard<std::mutex> lock(HookMutex());
    HookTable().clear();
}

namespace shim {

std::vector<std::shared_ptr<PromptHook>> SnapshotPromptHooks()
{
    return GetPromptHooks();
}

} // namespace shim
} // namespace jiuwen
