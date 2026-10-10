/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Tool 非 inline 成员与 ToolInfo::createToolInfo 的 shim 实现。
 * WaitForUserInput 仍为桩：tvservice 未调用该入口（人机交互走内建
 * InteractionTool 工具，见 agent_bridge.cpp 与 openjiuwen-capi 的 InteractionTool）。
 * createToolInfo 按 ToolInfoBuilder 的 schema 风格用 nlohmann 重建参数 JSON Schema 字符串。
 */
#include "shim_detail.h"

#if !defined(_WIN32)
#include <dlfcn.h>
#endif

namespace jiuwen {

const std::string& Tool::getToolName() const
{
    return toolInfo_.name;
}

const std::string& Tool::getDescription() const
{
    return toolInfo_.description;
}

ToolInfo Tool::getToolInfo() const
{
    return toolInfo_;
}

void Tool::SetAgentId(const std::string& agentId)
{
    agentId_ = agentId;
}

const std::string& Tool::GetAgentId() const
{
    return agentId_;
}

UserResponse Tool::WaitForUserInput(const std::string& feedback, UserInputType inputType, uint64_t timeoutMs,
                                    const std::vector<std::string>& options)
{
    (void)feedback;
    (void)inputType;
    (void)timeoutMs;
    (void)options;
    UserResponse response;
    response.responseType = UserResponseType::ERROR;
    response.errorMessage = "shim stub: use InteractionTool for user interaction";
    return response;
}

ToolInfo ToolInfo::createToolInfo(const std::string& name, const std::string& description,
                                  const std::vector<std::tuple<std::string, std::string, std::string, bool>>&
                                      parameterDefinitions,
                                  const std::unordered_map<std::string, AnyValue>& outputParam)
{
    ToolInfo info;
    info.name = name;
    info.description = description;
    info.params = parameterDefinitions;
    info.outputParam = outputParam;

    // 参数 JSON Schema（与原 ToolInfoBuilder 产物风格一致）：
    // {"type":"object","properties":{"<p>":{"type":..,"description":..}},"required":[..]}
    nlohmann::json properties = nlohmann::json::object();
    nlohmann::json required = nlohmann::json::array();
    for (const auto& definition : parameterDefinitions) {
        const std::string& paramName = std::get<0>(definition);
        const std::string& paramType = std::get<1>(definition);
        const std::string& paramDesc = std::get<2>(definition);
        const bool paramRequired = std::get<3>(definition);
        nlohmann::json property = nlohmann::json::object();
        property["type"] = paramType;
        property["description"] = paramDesc;
        properties[paramName] = property;
        if (paramRequired) {
            required.push_back(paramName);
        }
    }
    nlohmann::json schema = nlohmann::json::object();
    schema["type"] = "object";
    schema["properties"] = properties;
    if (!required.empty()) {
        schema["required"] = required;
    }

    info.parametersSchema.name = name;
    info.parametersSchema.description = description;
    info.parametersSchema.param = schema.dump();
    info.parametersSchema.isRequired = !required.empty();
    return info;
}

namespace shim {

// ============================================================
// 设备诊断日志（hilog 优先，宿主回退 stderr）
// ============================================================
namespace {
// 进程内一次性 dlopen libhilog.so；拿不到（宿主机/沙箱）则回退 stderr。
struct HilogApi {
    void* handle = nullptr;
    int (*print)(int type, int level, unsigned int domain, const char* tag, const char* fmt, ...) = nullptr;
    HilogApi()
    {
#if defined(_WIN32)
        // Windows has no hilog runtime. Keep the same stderr fallback used
        // on a Linux host and make the handle path a no-op.
        handle = nullptr;
#else
        handle = dlopen("libhilog.so", RTLD_LAZY | RTLD_GLOBAL);
        if (handle != nullptr) {
            print = reinterpret_cast<int (*)(int, int, unsigned int, const char*, const char*, ...)>(
                dlsym(handle, "HiLogPrint"));
        }
#endif
    }
};
} // namespace

void DeviceLog(int level, const std::string& message)
{
    static HilogApi api;
    if (api.print != nullptr) {
        // HiLogPrint 需隐私标注格式：先整体拼好消息体再输出。
        api.print(1 /* LOG_CORE */, level, 0xA00002, "Jiuwen-Shim", "%{public}s", message.c_str());
    } else {
        std::fprintf(stderr, "[jiuwen-shim] %s\n", message.c_str());
    }
}

} // namespace shim

} // namespace jiuwen
