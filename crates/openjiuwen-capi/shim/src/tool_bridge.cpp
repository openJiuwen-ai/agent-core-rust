/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Tool 非 inline 成员与 ToolInfo::createToolInfo 的 shim 实现。
 * WaitForUserInput 为桩：旧实现的 InteractionManager 通道未在 shim 中重建
 * （见 README 的“桩清单”）。createToolInfo 按 ToolInfoBuilder 的 schema
 * 风格用 nlohmann 重建参数 JSON Schema 字符串。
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
    // 桩：shim 未接 InteractionManager（交互等待通道），直接返回 ERROR。
    UserResponse response;
    response.responseType = UserResponseType::ERROR;
    response.errorMessage = "shim stub: interaction channel is not wired";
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

// ============================================================
// 内置 InteractionTool（旧内核内置工具面；设备回归案例 2026-09-24）
// ============================================================
// 旧内核在 tool_engine/tool_manager/ToolManager.cpp 的 GetInternalToolList
// 中按需合成该工具，并在 controller/handler/CallTool.cpp 特判分发到
// controller::InteractionTool::Invoke（InteractionHelper 人机交互通道）。
// tvservice 的 AgentManager::GetOrCreateAgent 会 AddTools("InteractionTool")，
// shim 若不内置注册则 add_registered_tool 失败 → AddTools 整体失败。
// 交互通道未下沉（桩清单），invoke 返回旧内核"用户输入超时"语义的结构化
// 结果，react 循环可据此优雅继续（改走其他工具或收尾）。
namespace {

class ShimInteractionTool : public Tool {
public:
    ShimInteractionTool() : Tool(SetToolInfo()) {}

    static ToolInfo SetToolInfo()
    {
        return ToolInfo::createToolInfo(
            "InteractionTool",
            "[重要]InteractionTool人机交互工具。\n"
            "使用场景:\n"
            "1. 当其他工具缺少必要参数时,必须使用此工具向用户获取缺失信息\n"
            "2. 当需要用户确认重要操作时(如删除文件、发送邮件等)\n"
            "3. 当需要用户在多个选项中选择时\n"
            "4. 当工具执行失败需要用户提供额外信息时\n"
            "注意:请提供清晰、具体的提示信息,避免模糊表述。任何情况都不要询问用户图片路径。\n"
            "注意:不要再次连续调用InteractionTool询问相同问题。\n"
            "超时处理:\n"
            " - 若发生超时(TIMEOUT),不要重复调用本工具或重复询问同一问题;\n",
            {std::make_tuple("feedback", "需要向用户显示的提示信息,用于获取用户输入", "string", true),
             std::make_tuple("inputType", "输入类型:TEXT(文本), CHOICE(选择), NUMERIC(数值), PHOTO(图片)",
                             "string", false),
             std::make_tuple("options", "选择项列表(当inputType为CHOICE时使用)", "array", false),
             std::make_tuple("timeoutMs", "超时时间(毫秒),默认30000", "number", false)});
    }

    std::string invoke(const std::string& params) override
    {
        (void)params;
        nlohmann::json result = nlohmann::json::object();
        result["status"] = "FAILED";
        result["output"] =
            "用户输入超时。请不要再次请求相同的用户输入。尝试其他可用的工具是否能够补充输入，"
            "如果仍然无法获取有效输入，任务结束";
        return result.dump();
    }
};

// 与 tvservice 侧 REGISTER_TOOL 同款机制：进程装载期注册。注册表与 runtime
// 均为函数级 static（首次使用时构造），无跨 TU 静态序问题。
const bool kInteractionToolRegistered = []() {
    const ErrorCode code = ResourceManager::GetInstance().RegisterTool(
        ShimInteractionTool::SetToolInfo(),
        []() -> std::shared_ptr<Tool> { return std::make_shared<ShimInteractionTool>(); });
    if (code != ErrorCode::SUCCESS) {
        shim::DeviceLog(6, "[jiuwen-shim] built-in InteractionTool registration failed");
    }
    return code == ErrorCode::SUCCESS;
}();

} // namespace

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
