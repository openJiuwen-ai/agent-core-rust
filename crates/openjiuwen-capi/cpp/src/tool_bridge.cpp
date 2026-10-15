/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Tool 非 inline 成员与 ToolInfo::createToolInfo 的 shim 实现。
 * WaitForUserInput 转发 capi（openjiuwen_tool_wait_for_user_input）：在 C 工具
 * 回调线程上经 InteractionBroker 等待 SubmitUserInputResponse 的回复，事件
 * 形状与内建 InteractionTool 一致（agent_bridge.cpp 的 interaction 分支）。
 * 注意：仅在“带会话通道的工具调度”（Agent::Invoke 期间）可用；直接 invoke
 * 或 workflow 组件上下文中调用会得到明确的 ERROR 响应。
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
    UserResponse response;
    response.responseType = UserResponseType::ERROR;
    // 构造请求转发 capi：wait 在 C 回调线程上注册 InteractionBroker、向
    // 会话流发 interaction 事件、阻塞等待 SubmitUserInputResponse。
    nlohmann::json request = nlohmann::json::object();
    request["feedback"] = feedback;
    request["inputType"] = static_cast<int>(inputType);
    request["timeoutMs"] = timeoutMs;
    nlohmann::json encodedOptions = nlohmann::json::array();
    for (const std::string& option : options) {
        encodedOptions.push_back(option);
    }
    request["options"] = encodedOptions;
    if (!agentId_.empty()) {
        request["agentId"] = agentId_;
    }
    shim::ErrorSlot err;
    shim::OwnedJsonRef out;
    if (openjiuwen_tool_wait_for_user_input(shim::Jv(request.dump()), out.ptr(), err.ptr()) !=
        OPENJIUWEN_STATUS_OK) {
        response.errorMessage =
            err.Message().empty() ? "tool wait for user input failed" : err.Message();
        return response;
    }
    const nlohmann::json reply = out.Parse();
    if (!reply.is_object()) {
        response.errorMessage = "tool wait for user input returned invalid payload";
        return response;
    }
    int responseType = reply.value("responseType", 3);
    if (responseType < 0 || responseType > 3) {
        responseType = 3;
    }
    response.responseType = static_cast<UserResponseType>(responseType);
    response.userInput = reply.value("userInput", std::string());
    response.errorMessage = reply.value("errorMessage", std::string());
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
    // params tuple 顺序与原版 Build() 一致：（名称、描述、类型、必填）。
    nlohmann::json properties = nlohmann::json::object();
    nlohmann::json required = nlohmann::json::array();
    for (const auto& definition : parameterDefinitions) {
        const std::string& paramName = std::get<0>(definition);
        const std::string& paramDesc = std::get<1>(definition);
        const std::string& paramType = std::get<2>(definition);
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
    // 无论是否有必选参数都填充 required（原版注释：符合 OpenAI 调用格式）。
    schema["required"] = required;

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
