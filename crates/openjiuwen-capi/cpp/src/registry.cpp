/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * ResourceManager 与进程内注册表：
 * - 懒建全局 capi runtime（worker_threads=0 走默认）；
 * - RegisterTool / RegisterWorkflow：本地登记 + 注册 capi tool
 *   （workflow 以“工具”形态暴露给 react agent——tvservice 的实际用法）；
 * - RegisterComponent：本地登记，组件实例在节点运行期懒建（对齐旧引擎）；
 * - RegisterModel / RegisterDB / MCP / Intent / Skill：骨架存根（见 README）。
 */
#include "shim_detail.h"

#include <cstdio>
#include <unordered_set>

namespace jiuwen {
namespace shim {

// ============================================================
// 全局 runtime
// ============================================================

openjiuwen_runtime* EnsureRuntime()
{
    static openjiuwen_runtime* runtime = []() -> openjiuwen_runtime* {
        openjiuwen_runtime_options options{};
        options.struct_size = sizeof(options);
        options.worker_threads = 0; // 默认线程数
        openjiuwen_runtime* handle = nullptr;
        ErrorSlot err;
        if (openjiuwen_runtime_new(&options, &handle, err.ptr()) != OPENJIUWEN_STATUS_OK) {
            DeviceLog(6, "[jiuwen-shim] openjiuwen_runtime_new failed: " + err.Message());
            return nullptr;
        }
        if (openjiuwen_runtime_start(handle, err.ptr()) != OPENJIUWEN_STATUS_OK) {
            DeviceLog(6, "[jiuwen-shim] openjiuwen_runtime_start failed: " + err.Message());
            openjiuwen_runtime_free(handle);
            return nullptr;
        }
        return handle;
    }();
    return runtime;
}

std::mutex& ShimMutex()
{
    static std::mutex mutex;
    return mutex;
}

std::unordered_map<std::string, ComponentEntry>& ComponentCreators()
{
    static std::unordered_map<std::string, ComponentEntry> creators;
    return creators;
}

std::unordered_map<std::string, ToolEntry>& ToolCreators()
{
    static std::unordered_map<std::string, ToolEntry> creators;
    return creators;
}

std::unordered_map<std::string, WorkflowEntry>& WorkflowCreators()
{
    static std::unordered_map<std::string, WorkflowEntry> creators;
    return creators;
}

std::unordered_map<std::string, std::shared_ptr<Workflow>>& WorkflowInstances()
{
    static std::unordered_map<std::string, std::shared_ptr<Workflow>> instances;
    return instances;
}

std::unordered_map<std::string, AgentEntry>& AgentCreators()
{
    static std::unordered_map<std::string, AgentEntry> creators;
    return creators;
}

// ============================================================
// ToolInfo → 参数 JSON Schema
// ============================================================

nlohmann::json ToolInfoInputParams(const ToolInfo& info)
{
    nlohmann::json properties = nlohmann::json::object();
    nlohmann::json required = nlohmann::json::array();
    for (const auto& definition : info.params) {
        nlohmann::json property = nlohmann::json::object();
        property["type"] = std::get<1>(definition);
        property["description"] = std::get<2>(definition);
        properties[std::get<0>(definition)] = property;
        if (std::get<3>(definition)) {
            required.push_back(std::get<0>(definition));
        }
    }
    nlohmann::json schema = nlohmann::json::object();
    schema["type"] = "object";
    schema["properties"] = properties;
    if (!required.empty()) {
        schema["required"] = required;
    }
    return schema;
}

// ============================================================
// 工具 trampoline：capi tool invoke → C++ Tool::invoke
// ============================================================

ToolTrampolineData::ToolTrampolineData() = default;

openjiuwen_status ToolInvokeTrampoline(void* userdata, openjiuwen_json_view inputs,
                                       openjiuwen_owned_json* output, openjiuwen_error* error)
{
    auto* self = static_cast<ToolTrampolineData*>(userdata);
    std::lock_guard<std::mutex> callLock(self->mutex);
    try {
    if (self->tool == nullptr) {
        ToolEntry entry;
        {
            std::lock_guard<std::mutex> lock(ShimMutex());
            const auto it = ToolCreators().find(self->name);
            if (it != ToolCreators().end()) {
                entry = it->second;
            }
        }
        if (!entry.creator) {
            SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                     "shim: tool '" + self->name + "' is not registered");
            return OPENJIUWEN_STATUS_CALLBACK_ERROR;
        }
        self->tool = entry.creator();
        if (self->tool == nullptr) {
            SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                     "shim: creator for tool '" + self->name + "' returned null");
            return OPENJIUWEN_STATUS_CALLBACK_ERROR;
        }
    }
    const std::string params = ToString(inputs);
    const std::string result = self->tool->invoke(params);
    // 结果是 JSON 文本则原样透传，否则包一层（宽容语义，对齐旧 CallTool 钩子）。
    try {
        const nlohmann::json parsed = nlohmann::json::parse(result);
        (void)parsed;
        return WriteJson(result, output, error);
    } catch (const std::exception&) {
        nlohmann::json wrapped = nlohmann::json::object();
        wrapped["result"] = result;
        return WriteJson(wrapped.dump(), output, error);
    }
    } catch (const std::exception& ex) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 std::string("shim: tool invocation threw: ") + ex.what());
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    } catch (...) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR, "shim: tool invocation threw");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
}

void DestroyToolTrampoline(void* userdata)
{
    delete static_cast<ToolTrampolineData*>(userdata);
}

// ============================================================
// 工作流工具 trampoline：capi tool invoke → 建图 → workflow_run
// ============================================================

openjiuwen_status WorkflowToolInvokeTrampoline(void* userdata, openjiuwen_json_view inputs,
                                               openjiuwen_owned_json* output, openjiuwen_error* error)
{
    auto* self = static_cast<ToolTrampolineData*>(userdata);
    try {
    WorkflowEntry entry;
    {
        std::lock_guard<std::mutex> lock(ShimMutex());
        const auto it = WorkflowCreators().find(self->name);
        if (it != WorkflowCreators().end()) {
            entry = it->second;
        }
    }
    if (!entry.creator) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 "shim: workflow '" + self->name + "' is not registered");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
    // 每次调用建新图（对齐旧 WorkflowFactory），组件实例全新。
    const std::shared_ptr<Workflow> workflow = entry.creator();
    if (workflow == nullptr) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 "shim: creator for workflow '" + self->name + "' returned null");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
    nlohmann::json userInputs = nlohmann::json::object();
    if (inputs.size > 0 && inputs.data != nullptr) {
        try {
            userInputs = nlohmann::json::parse(ToString(inputs));
        } catch (const std::exception&) {
            userInputs = nlohmann::json::object();
        }
    }
    const WorkflowRunResult run = RunWorkflowShim(workflow, userInputs, "", "", "");
    if (!run.ok) {
        nlohmann::json failure = nlohmann::json::object();
        failure["error"] = run.error;
        return WriteJson(failure.dump(), output, error);
    }
    return WriteJson(run.output.dump(), output, error);
    } catch (const std::exception& ex) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 std::string("shim: workflow invocation threw: ") + ex.what());
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    } catch (...) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR, "shim: workflow invocation threw");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
}

namespace {

// （RegisterCapiTool 由下方 shim 命名空间定义；EnsureWorkflowToolRegistered 可见。）

} // namespace

// 注册 capi tool card（工具与工作流共用）。
bool RegisterCapiTool(const ToolInfo& info, void* userdata, openjiuwen_tool_invoke_fn invoke,
                      openjiuwen_userdata_destroy_fn destroy)
{
    openjiuwen_runtime* runtime = EnsureRuntime();
    if (runtime == nullptr) {
        return false;
    }
    openjiuwen_tool_card card{};
    card.struct_size = sizeof(card);
    card.id = Sv(info.name);
    card.name = Sv(info.name);
    card.description = Sv(info.description);
    const std::string schema = ToolInfoInputParams(info).dump();
    card.input_params = Jv(schema);
    openjiuwen_tool_callbacks callbacks{};
    callbacks.struct_size = sizeof(callbacks);
    callbacks.userdata = userdata;
    callbacks.invoke = invoke;
    callbacks.destroy = destroy;
    ErrorSlot err;
    return openjiuwen_resource_register_tool(runtime, &card, &callbacks, err.ptr()) == OPENJIUWEN_STATUS_OK;
}

// 注册 / 确保 workflow 已以“工具”形态注册进 capi。
bool EnsureWorkflowToolRegistered(const std::string& name)
{
    static std::unordered_set<std::string> registered;
    static std::mutex registeredMutex;
    std::lock_guard<std::mutex> registeredLock(registeredMutex);
    if (registered.count(name) > 0) {
        return true;
    }
    ToolInfo info;
    {
        std::lock_guard<std::mutex> lock(ShimMutex());
        const auto it = WorkflowCreators().find(name);
        if (it == WorkflowCreators().end() || !it->second.creator) {
            return false;
        }
        info = it->second.info;
    }
    auto* trampoline = new ToolTrampolineData();
    trampoline->name = name;
    if (!RegisterCapiTool(info, trampoline, &WorkflowToolInvokeTrampoline, &DestroyToolTrampoline)) {
        delete trampoline;
        return false;
    }
    registered.insert(name);
    return true;
}

} // namespace shim

// ============================================================
// ResourceManager
// ============================================================

ResourceManager& ResourceManager::GetInstance()
{
    static ResourceManager instance;
    return instance;
}

ErrorCode ResourceManager::RegisterTool(const ToolInfo& toolInfo,
                                        std::function<std::shared_ptr<Tool>()> creator)
{
    if (toolInfo.name.empty() || !creator) {
        return ErrorCode::TOOL_NAME_IS_EMPTY;
    }
    {
        std::lock_guard<std::mutex> lock(shim::ShimMutex());
        shim::ToolCreators()[toolInfo.name] = shim::ToolEntry{toolInfo, std::move(creator)};
    }
    auto* trampoline = new shim::ToolTrampolineData();
    trampoline->name = toolInfo.name;
    // creator 已被移走，trampoline 在运行期回查注册表（见 ToolInvokeTrampoline）。
    if (!shim::RegisterCapiTool(toolInfo, trampoline, shim::ToolInvokeTrampoline, shim::DestroyToolTrampoline)) {
        delete trampoline;
        // 本地登记仍成功：与旧内核“注册恒成功”的语义保持一致，capi 侧失败只打日志。
        shim::DeviceLog(6, "[jiuwen-shim] capi tool registration failed for '" + toolInfo.name + "'");
    }
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterMCPServer(const std::string& serverInfo)
{
    (void)serverInfo;
    // 骨架存根：MCP 客户端配置未下沉到 Rust 内核（README 桩清单）。
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterIntent(const std::string& intentInfo)
{
    (void)intentInfo;
    // 骨架存根：意图工具配置未下沉（README 桩清单）。
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterSkill(const SkillResourceConfig& skillConfig)
{
    std::lock_guard<std::mutex> lock(shim::ShimMutex());
    (void)skillConfig;
    // 骨架存根：skill 目录扫描未下沉（README 桩清单）。
    return ErrorCode::SUCCESS;
}

std::vector<SkillListItem> ResourceManager::ListSkills()
{
    return {};
}

bool ResourceManager::SetSkillEnabled(const std::string& name, bool enabled)
{
    (void)name;
    (void)enabled;
    return false;
}

ErrorCode ResourceManager::RegisterComponent(const std::string& type, const std::string& version,
                                             std::function<std::unique_ptr<jiuwen::Component>(
                                                 const jiuwen::ComponentConfig&)> creator)
{
    (void)version; // 旧 ComponentFactory 同款：查找键只有 type
    if (type.empty() || !creator) {
        return ErrorCode::INVALID_PARAM;
    }
    std::lock_guard<std::mutex> lock(shim::ShimMutex());
    shim::ComponentCreators()[type] = shim::ComponentEntry{std::move(creator)};
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterWorkflow(const ToolInfo& workflowInfo,
                                            std::function<std::shared_ptr<jiuwen::Workflow>()> creator)
{
    if (workflowInfo.name.empty() || !creator) {
        return ErrorCode::WORKFLOW_NAME_IS_EMPTY;
    }
    {
        std::lock_guard<std::mutex> lock(shim::ShimMutex());
        shim::WorkflowCreators()[workflowInfo.name] = shim::WorkflowEntry{workflowInfo, creator};
    }
    // 1) 以"工具"形态注册（react agent 的调用面，tvservice 实际用法）。
    if (!shim::EnsureWorkflowToolRegistered(workflowInfo.name)) {
        shim::DeviceLog(6, "[jiuwen-shim] capi workflow-tool registration failed for '" + workflowInfo.name + "'");
    }
    // 2) 登记到 capi workflow registry（供节点 type=workflow 引用）。
    const std::shared_ptr<Workflow> workflow = creator();
    if (workflow != nullptr) {
        {
            std::lock_guard<std::mutex> lock(shim::ShimMutex());
            shim::WorkflowInstances()[workflowInfo.name] = workflow;
        }
        std::string builderJson;
        if (shim::GetWorkflowBuilderJson(workflow, &builderJson) && !builderJson.empty()) {
            shim::ErrorSlot err;
            if (openjiuwen_resource_register_workflow(shim::Sv(workflowInfo.name), shim::Jv(builderJson),
                                                      err.ptr()) != OPENJIUWEN_STATUS_OK) {
                shim::DeviceLog(6, "[jiuwen-shim] capi workflow registration failed for '" + workflowInfo.name +
                                        "': " + err.Message());
            }
        }
    }
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterAgent(const AgentCard& agentInfo,
                                         std::function<std::shared_ptr<jiuwen::Agent>()> creator)
{
    if (agentInfo.name.empty() || !creator) {
        return ErrorCode::AGENT_NAME_IS_EMPTY;
    }
    std::lock_guard<std::mutex> lock(shim::ShimMutex());
    shim::AgentCreators()[agentInfo.name] = shim::AgentEntry{agentInfo, std::move(creator)};
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterModel(const std::string& name,
                                         std::function<std::unique_ptr<jiuwen::BaseModel>(
                                             const jiuwen::ModelConfig&)> creator)
{
    (void)name;
    (void)creator;
    // 骨架存根：模型由 Rust 内核按 configure 的 api_key/api_base/model_name
    // 直连，不再走 C++ BaseModel 工厂（README 桩清单）。
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterDB(const std::string& name,
                                      std::function<std::shared_ptr<jiuwen::BaseDB>(
                                          const jiuwen::DBConfig&)> creator)
{
    (void)name;
    (void)creator;
    // 骨架存根：上下文引擎的 DB 层未下沉（README 桩清单）。
    return ErrorCode::SUCCESS;
}

} // namespace jiuwen
