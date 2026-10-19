/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * ResourceManager 与进程内注册表：
 * - 懒建全局 capi runtime（worker_threads=0 走默认）；
 * - RegisterTool / RegisterWorkflow：本地登记 + 注册 capi tool
 *   （workflow 以“工具”形态暴露给 react agent——tvservice 的实际用法）；
 * - RegisterComponent：本地登记，组件实例在节点运行期懒建（对齐旧引擎）；
 * - RegisterSkill / ListSkills / SetSkillEnabled：转发 capi skill 面（skill.rs）；
 * - RegisterMCPServer：双格式——旧 {"toolServers":{...}} 经适配层转内核
 *   McpServerConfig 逐服务器注册，新格式直传 capi（check.md P4）；
 * - RegisterModel：宿主 BaseModel 经 trampoline 实现内核 ModelClientFactory SPI
 *   （model_provider.rs，AgentConfig.modelConfig.conf["client_provider"] 引用）；
 * - RegisterIntent：意图配置转发 capi（intent.rs，一个意图一个工具，执行回调
 *   走 ArktsWrapper::invoke("intentExecute", ...)）；
 * - RegisterAgent：子智能体挂成“委派工具”（agent_delegate.rs，名字 = 智能体名，
 *   模型调用时经 trampoline 回 creator 建子 Agent 同步执行；流事件转发到父
 *   会话、父取消传递给子 Agent——check.md P6）。
 */
#include "shim_detail.h"

#include <atomic>
#include <cstdio>
#include <unordered_set>
#include <thread>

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

std::unordered_set<std::string>& HostModelProviders()
{
    static std::unordered_set<std::string> names;
    return names;
}

bool HasHostModelProvider(const std::string& name)
{
    std::lock_guard<std::mutex> lock(ShimMutex());
    return HostModelProviders().count(name) != 0;
}

std::unordered_map<std::string, DBCreator>& DBCreators()
{
    static std::unordered_map<std::string, DBCreator> creators;
    return creators;
}

ErrorCode DeletePersistentMemory(const AgentConfig& config, const std::string& sessionId,
                                 DeleteMemoryMode mode)
{
    // The original public path only implements LONG_TERM/ALL. Other modes
    // carry no record IDs or predicates, so must not silently delete data.
    if (mode != DeleteMemoryMode::ALL) return ErrorCode::INVALID_PARAM;
    const auto& configs = config.contextEngineConfig.dbConfigs;
    if (!configs.count(DBType::RDB) || !configs.count(DBType::VDB))
        return ErrorCode::DELETE_MEMORY_FAILED;
    try {
        std::map<DBType, std::shared_ptr<BaseDB>> databases;
        for (auto type : {DBType::RDB, DBType::VDB}) {
            const auto& dbConfig = configs.at(type);
            DBCreator creator;
            {
                std::lock_guard<std::mutex> lock(ShimMutex());
                auto it = DBCreators().find(dbConfig.dbProvider);
                if (it != DBCreators().end()) creator = it->second;
            }
            if (!creator) return ErrorCode::DELETE_MEMORY_FAILED;
            auto db = creator(dbConfig);
            if (!db || !db->Init(dbConfig)) return ErrorCode::DELETE_MEMORY_FAILED;
            databases[type] = std::move(db);
        }
        std::vector<DBCondition> user = {{"agent_id", "=", config.id},
                                       {"user_id", "=", std::string("DefaultUser")}};
        auto conversation = user;
        conversation.push_back({"conv_id", "=", sessionId});
        bool embeddings = databases.at(DBType::VDB)->Delete("embeddings", conversation);
        bool profile = databases.at(DBType::RDB)->Delete("user_profile", user);
        bool heap = databases.at(DBType::VDB)->Delete("heap", user);
        return embeddings && profile && heap ? ErrorCode::SUCCESS : ErrorCode::DELETE_MEMORY_FAILED;
    } catch (...) { return ErrorCode::DELETE_MEMORY_FAILED; }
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
        // params tuple 顺序与原版 Build() 一致：（名称、描述、类型、必填）。
        nlohmann::json property = nlohmann::json::object();
        property["type"] = std::get<2>(definition);
        property["description"] = std::get<1>(definition);
        properties[std::get<0>(definition)] = property;
        if (std::get<3>(definition)) {
            required.push_back(std::get<0>(definition));
        }
    }
    nlohmann::json schema = nlohmann::json::object();
    schema["type"] = "object";
    schema["properties"] = properties;
    // 无论是否有必选参数都填充 required（原版注释：符合 OpenAI 调用格式）。
    schema["required"] = required;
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
    std::shared_ptr<openjiuwen_tool_channel> channel(openjiuwen_tool_channel_capture(), openjiuwen_tool_channel_free);
    auto execution = std::make_shared<WorkflowExecution>();
    std::function<void(const std::shared_ptr<StreamData>&)> emitter;
    if (channel) {
        OwnedJsonRef identity;
        ErrorSlot channelError;
        if (openjiuwen_tool_channel_identity(channel.get(), identity.ptr(), channelError.ptr()) != OPENJIUWEN_STATUS_OK)
            throw std::runtime_error(channelError.Message());
        auto ids = identity.Parse();
        execution->agentId = ids.value("agent_id", std::string());
        execution->sessionId = ids.value("session_id", std::string());
        emitter = [channel, execution](const std::shared_ptr<StreamData>& data) {
            nlohmann::json event = {{"payload", data->payload}, {"code", data->code},
                                    {"modes", data->modes}, {"headers", data->headers}};
            ErrorSlot error;
            if (openjiuwen_tool_channel_emit(channel.get(), Jv(event.dump()), error.ptr()) != OPENJIUWEN_STATUS_OK)
                execution->Cancel();
        };
    }
    struct Watcher {
        std::atomic<bool> done{false};
        std::thread thread;
        ~Watcher() { done = true; if (thread.joinable()) thread.join(); }
    } watcher;
    if (channel) watcher.thread = std::thread([&] {
        while (!watcher.done) {
            if (openjiuwen_tool_channel_cancelled(channel.get())) { execution->Cancel(); return; }
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
    });
    const WorkflowRunResult run = RunWorkflowShim(workflow, userInputs, execution->agentId, "",
                                                   execution->sessionId, emitter, {}, execution);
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

// ============================================================
// 宿主模型 / 意图 / 子智能体 trampoline（openjiuwen_json_call_fn）
// ============================================================

openjiuwen_string_view JsonCallReply(const std::string& text)
{
    // Rust 端（string_from_view）在调用返回前立即拷贝，thread_local buffer
    // 承载即可；空 view（data=null/size=0）是失败信号，文本必须非空。
    thread_local std::string buffer;
    buffer = text;
    if (buffer.empty()) {
        buffer = " ";
    }
    return openjiuwen_string_view{reinterpret_cast<const uint8_t*>(buffer.data()), buffer.size()};
}

namespace {

// 内核 BaseMessage serde JSON（{"role","content",...}）→ C++ 消息家族，
// 宿主 BaseModel 的格式化器按具体类型取字段（对齐旧引擎的消息消费面）。
std::string OptionalText(const nlohmann::json& item, const char* key,
                         const std::string& fallback = {})
{
    const auto it = item.find(key);
    return it != item.end() && it->is_string() ? it->get<std::string>() : fallback;
}

std::shared_ptr<BaseMessage> JsonToBaseMessage(const nlohmann::json& item)
{
    const std::string role = item.value("role", std::string());
    std::string contentStr;
    if (item.contains("content") && !item["content"].is_null()) {
        const nlohmann::json& content = item["content"];
        // string 原样；结构化 content（多模态数组等）序列化为 JSON 文本。
        contentStr = content.is_string() ? content.get<std::string>() : content.dump();
    }
    if (role == "system") {
        return std::make_shared<SystemMessage>(contentStr);
    }
    if (role == "user") {
        return std::make_shared<UserMessage>(contentStr);
    }
    if (role == "assistant") {
        auto message = std::make_shared<AIMessage>(contentStr);
        message->reasonContent = OptionalText(item, "reasoning_content");
        if (item.contains("tool_calls") && item["tool_calls"].is_array()) {
            for (const nlohmann::json& call : item["tool_calls"]) {
                // 内核 wire 是平铺（{"id","type","name","arguments"}），
                // C++ ToolCall 持 function.name / function.arguments。
                ToolCall toolCall;
                toolCall.id = OptionalText(call, "id");
                toolCall.type = OptionalText(call, "type", "function");
                toolCall.function.name = OptionalText(call, "name");
                toolCall.function.arguments = OptionalText(call, "arguments", "{}");
                message->toolCalls.push_back(std::move(toolCall));
            }
        }
        return message;
    }
    if (role == "tool") {
        return std::make_shared<ToolResultMessage>(OptionalText(item, "name"),
                                                   OptionalText(item, "tool_call_id"), contentStr);
    }
    return std::make_shared<BaseMessage>(role, contentStr);
}

// 内核 ToolInfo serde JSON（{"name","description","parameters"}）→ C++ ToolInfo
// （schema 文本放 parametersSchema.param，旧模型格式化器的消费位）。
ToolInfo JsonToToolInfo(const nlohmann::json& item)
{
    ToolInfo info;
    info.name = item.value("name", std::string());
    info.description = item.value("description", std::string());
    if (item.contains("parameters") && item["parameters"].is_object()) {
        info.parametersSchema.name = info.name;
        info.parametersSchema.description = info.description;
        info.parametersSchema.param = item["parameters"].dump();
    }
    return info;
}

// 宿主 AIMessage → 内核 AssistantMessage serde JSON（content / tool_calls /
// usage_metadata —— 字段名对齐 models::message.rs）。
std::string AiMessageToJson(const AIMessage& message)
{
    nlohmann::json reply = nlohmann::json::object();
    reply["role"] = "assistant";
    reply["content"] = message.content;
    if (!message.reasonContent.empty()) reply["reasoning_content"] = message.reasonContent;
    if (!message.toolCalls.empty()) {
        nlohmann::json calls = nlohmann::json::array();
        for (const ToolCall& call : message.toolCalls) {
            nlohmann::json entry = nlohmann::json::object();
            entry["id"] = call.id;
            entry["type"] = call.type.empty() ? "function" : call.type;
            entry["name"] = call.function.name;
            entry["arguments"] = call.function.arguments;
            calls.push_back(std::move(entry));
        }
        reply["tool_calls"] = std::move(calls);
    }
    if (message.usageMetadata.has_value()) {
        const UsageMetadata& usage = *message.usageMetadata;
        nlohmann::json meta = nlohmann::json::object();
        meta["input_tokens"] = usage.promptTokens;
        meta["output_tokens"] = usage.completionTokens;
        meta["total_tokens"] = usage.totalTokens;
        meta["model_name"] = usage.modelName;
        if (usage.code >= 0) {
            meta["code"] = usage.code;
        }
        if (!usage.errmsg.empty()) {
            meta["err_msg"] = usage.errmsg;
        }
        reply["usage_metadata"] = std::move(meta);
    }
    return reply.dump();
}

openjiuwen_string_view FailedJsonCall()
{
    return openjiuwen_string_view{nullptr, 0};
}

// ModelInvokeTrampoline / ModelStreamTrampoline 共用：request JSON →
// ModelConfig + messages + tools（wire 对齐原版 LLMComponent 的 content map：
// apiKey / apiBase 进基类，模型名进 conf，conf 透传给宿主实现）。
bool ParseModelRequest(const nlohmann::json& req, ModelConfig& config,
                       std::vector<std::shared_ptr<BaseMessage>>& messages, VectorToolInfo& tools)
{
    config.apiKey = req.value("apiKey", std::string());
    config.apiBase = req.value("baseUrl", std::string());
    if (req.contains("config") && req["config"].is_object()) {
        for (const auto& entry : req["config"].items()) {
            if (!entry.value().is_null()) config.conf[entry.key()] = JsonToAnyValue(entry.value());
        }
        const auto format = req["config"].find("_legacy_format_type");
        if (format != req["config"].end() && format->is_number_integer()) {
            config.formatType = static_cast<FormatType>(format->get<int>());
        }
        config.conf.erase("_legacy_format_type");
    }
    config.conf["model"] = AnyValue(req.value("model", std::string()));
    if (req.contains("messages") && req["messages"].is_array()) {
        for (const nlohmann::json& item : req["messages"]) {
            if (item.is_object()) {
                messages.push_back(JsonToBaseMessage(item));
            }
        }
    }
    if (req.contains("tools") && req["tools"].is_array()) {
        for (const nlohmann::json& item : req["tools"]) {
            if (item.is_object()) {
                tools.push_back(JsonToToolInfo(item));
            }
        }
    }
    return !messages.empty();
}

// 当前工具调用的父会话 id（Rust TLS 槽；非会话态调用返回空）。视图指向
// 库内 thread_local 存储，仅在本线程下一次调用前有效——立即拷贝。
std::string CurrentToolInvocationSession()
{
    const openjiuwen_string_view view = openjiuwen_tool_invocation_session();
    if (view.data == nullptr || view.size == 0) {
        return std::string();
    }
    return std::string(reinterpret_cast<const char*>(view.data), view.size);
}

// Forward child data with its modes and headers intact. A child terminal
// marker must not terminate the parent's stream; its result is a tool result.
bool EmitSubAgentChunk(const StreamData& data)
{
    if (data.code == static_cast<int>(StreamCode::MESSAGE_END)) return true;
    nlohmann::json event = {{"payload", data.payload}, {"code", data.code},
                           {"modes", data.modes}, {"headers", data.headers}};
    ErrorSlot error;
    auto status = openjiuwen_tool_emit_stream_chunk(Sv(std::string("host_stream")), 0,
                                                   Jv(event.dump()), error.ptr());
    return status != OPENJIUWEN_STATUS_CLOSED;
}

// ===== MCP 旧配置适配（check.md P4） =====
// 旧接口输入（原版 ConfigParser::ParseFromJson，ResourceManager.cpp:43）：
// {"toolServers": {名: {url, endpoint, description, type, isActive, timeout,
// headers, sslConfig}}}，顶层另有可选全局 sslConfig。此处转成内核
// McpServerConfig（serde）后逐服务器注册。语义对齐：
// - sse 连接地址 = url + endpoint（原版 McpSSE.cpp:644）；
// - isActive=false 跳过（原版 GetActiveServers 只连 active）；
// - headers → auth_headers；sslVerify → verify_ssl；
// - sslCAInfo → ssl_cert (CA); sslCert/sslKey → client identity parameters;
// - timeout → request_timeout_seconds, applied to connection and RPC waits.

void ApplyMcpSslNode(const nlohmann::json& node, bool& verify, std::string& caInfo,
                     std::string& cert, std::string& key)
{
    if (!node.contains("sslConfig") || !node["sslConfig"].is_object()) {
        return;
    }
    const nlohmann::json& ssl = node["sslConfig"];
    if (ssl.contains("sslVerify") && ssl["sslVerify"].is_boolean()) {
        verify = ssl["sslVerify"].get<bool>();
    }
    if (ssl.contains("sslCAInfo") && ssl["sslCAInfo"].is_string()) {
        caInfo = ssl["sslCAInfo"].get<std::string>();
    }
    if (ssl.contains("sslCert") && ssl["sslCert"].is_string()) {
        cert = ssl["sslCert"].get<std::string>();
    }
    if (ssl.contains("sslKey") && ssl["sslKey"].is_string()) {
        key = ssl["sslKey"].get<std::string>();
    }
}

nlohmann::json LegacyServerToMcpConfig(const std::string& serverName, const nlohmann::json& server,
                                       bool gVerify, const std::string& gCaInfo,
                                       const std::string& gCert, const std::string& gKey)
{
    bool verify = gVerify;
    std::string caInfo = gCaInfo;
    std::string cert = gCert;
    std::string key = gKey;
    ApplyMcpSslNode(server, verify, caInfo, cert, key);
    nlohmann::json config = nlohmann::json::object();
    config["server_id"] = serverName;
    config["server_name"] = serverName;
    config["server_path"] = server.value("url", std::string()) + server.value("endpoint", std::string());
    config["client_type"] = server.value("type", std::string("sse"));
    nlohmann::json headers = nlohmann::json::object();
    if (server.contains("headers") && server["headers"].is_object()) {
        for (const auto& item : server["headers"].items()) {
            if (item.value().is_string()) {
                headers[item.key()] = item.value().get<std::string>();
            }
        }
    }
    config["auth_headers"] = headers;
    config["verify_ssl"] = verify;
    if (!caInfo.empty()) config["ssl_cert"] = caInfo;
    config["params"] = nlohmann::json::object();
    if (!cert.empty()) config["params"]["client_certificate"] = cert;
    if (!key.empty()) config["params"]["client_private_key"] = key;
    if (server.contains("timeout")) {
        if (!server["timeout"].is_number() || server["timeout"].get<double>() <= 0)
            throw std::invalid_argument("MCP timeout must be positive seconds");
        config["params"]["request_timeout_seconds"] = server["timeout"];
    }
    return config;
}

} // namespace

openjiuwen_string_view ModelInvokeTrampoline(void* userdata, openjiuwen_json_view request)
{
    auto* self = static_cast<ModelTrampolineData*>(userdata);
    if (self == nullptr || !self->creator) {
        return FailedJsonCall();
    }
    try {
        const nlohmann::json req = nlohmann::json::parse(ToString(request));
        ModelConfig config;
        std::vector<std::shared_ptr<BaseMessage>> messages;
        VectorToolInfo tools;
        if (!ParseModelRequest(req, config, messages, tools)) {
            return FailedJsonCall();
        }
        // 每次调用建新模型实例（对齐旧 ModelFactory：creator 不缓存）。
        std::unique_ptr<BaseModel> model = self->creator(config);
        if (model == nullptr) {
            return FailedJsonCall();
        }
        // 原版 wire（LLMComponent.cpp:254）：content["messages"] = AnyValue(vector)。
        std::map<std::string, AnyValue> content;
        content["messages"] = AnyValue(messages);
        if (!tools.empty()) {
            content["tools"] = AnyValue(tools);
        }
        const std::shared_ptr<AIMessage> reply = model->Invoke(content, nullptr);
        if (reply == nullptr || !reply->errorMsg.empty()) {
            return FailedJsonCall();
        }
        return JsonCallReply(AiMessageToJson(*reply));
    } catch (const std::exception& ex) {
        DeviceLog(6, std::string("[jiuwen-sh] model trampoline threw: ") + ex.what());
        return FailedJsonCall();
    } catch (...) {
        return FailedJsonCall();
    }
}

openjiuwen_string_view ModelStreamTrampoline(void* userdata, openjiuwen_json_view request,
                                             openjiuwen_stream_emit_fn emit, void* emit_userdata)
{
    auto* self = static_cast<ModelTrampolineData*>(userdata);
    if (self == nullptr || !self->creator || emit == nullptr) {
        return FailedJsonCall();
    }
    try {
        const nlohmann::json req = nlohmann::json::parse(ToString(request));
        ModelConfig config;
        std::vector<std::shared_ptr<BaseMessage>> messages;
        VectorToolInfo tools;
        if (!ParseModelRequest(req, config, messages, tools)) {
            return FailedJsonCall();
        }
        std::unique_ptr<BaseModel> model = self->creator(config);
        if (model == nullptr) {
            return FailedJsonCall();
        }
        std::map<std::string, AnyValue> content;
        content["messages"] = AnyValue(messages);
        if (!tools.empty()) {
            content["tools"] = AnyValue(tools);
        }
        // 把 capi emit 包装成 BaseModel::Invoke 的流回调：宿主在 Invoke 内
        // 同步吐增量（content, index, StreamCode），逐个透传给 Rust 侧的
        // channel（fix check.md P5）。emit / emit_userdata 是本次调用的
        // 参数，Invoke 返回前始终有效。
        auto callback = [emit, emit_userdata](const std::string& delta, int index,
                                              StreamCode code) {
            const openjiuwen_string_view view{
                reinterpret_cast<const uint8_t*>(delta.data()), delta.size()};
            emit(emit_userdata, view, index, static_cast<int32_t>(code));
        };
        const std::shared_ptr<AIMessage> reply = model->Invoke(content, callback);
        if (reply == nullptr || !reply->errorMsg.empty()) {
            return FailedJsonCall();
        }
        // 返回值承载最终完整消息（tool_calls / usage）；Rust 侧将其落在
        // 收尾 chunk 上，不重复已流出的增量文本。
        return JsonCallReply(AiMessageToJson(*reply));
    } catch (const std::exception& ex) {
        DeviceLog(6, std::string("[jiuwen-sh] model stream trampoline threw: ") + ex.what());
        return FailedJsonCall();
    } catch (...) {
        return FailedJsonCall();
    }
}

openjiuwen_string_view IntentExecuteTrampoline(void* userdata, openjiuwen_json_view request)
{
    (void)userdata;
    const std::string payload = ToString(request);
#if defined(PLATFORM_CODE) && PLATFORM_CODE == 1
    try {
        const std::string result = ArktsWrapper().invoke("intentExecute", payload);
        // 原版 IntentCustomClient 同款：空回复 → 通用成功标记。
        return JsonCallReply(result.empty() ? std::string("Call intent tool finished") : result);
    } catch (const std::exception& ex) {
        DeviceLog(6, std::string("[jiuwen-shim] intent trampoline threw: ") + ex.what());
        return FailedJsonCall();
    } catch (...) {
        return FailedJsonCall();
    }
#else
    // 对齐原版非 OHOS 行为：文本结果（而非错误），消费方能观察到降级。
    (void)payload;
    return JsonCallReply("only support OHOS ArkTs");
#endif
}

openjiuwen_string_view AgentExecuteTrampoline(void* userdata, openjiuwen_json_view request)
{
    auto* self = static_cast<AgentTrampolineData*>(userdata);
    if (self == nullptr || !self->creator) {
        return FailedJsonCall();
    }
    try {
        // 每次委派独立子 Agent + 独立会话（capi 会话即建即毁，与父会话隔离）。
        const std::shared_ptr<Agent> agent = self->creator();
        if (agent == nullptr) {
            return FailedJsonCall();
        }
        static std::atomic<uint64_t> delegateCounter{0};
        const uint64_t seq = delegateCounter.fetch_add(1) + 1;
        auto message = std::make_shared<Request>();
        message->sessionId = "delegate-" + std::to_string(seq);
        message->requestId = message->sessionId;
        // 模型给出的调用参数 JSON 原文作为子任务 query。
        message->query = ToString(request);
        StreamFilter filter;
        filter.mode = StreamMode::OUTPUT;

        // ===== 流事件转发 + 取消传递（check.md P6） =====
        // 父会话 id 来自当前工具调用的会话通道（Rust TLS 槽；委派工具经
        // invoke_with_channel 分发时存在）。空 = 非会话态调用：退化为旧行为
        //（不转发、父 Cancel 不可达）。委派登记供父 Agent::Cancel 定向取消。
        const std::string parentSession = CurrentToolInvocationSession();
        shim::RegisterAgentDelegation(parentSession, agent, message->sessionId, message->requestId);
        struct DelegationScope {
            std::string parentSession;
            std::string subSession;
            ~DelegationScope() { shim::EraseAgentDelegation(parentSession, subSession); }
        } delegationScope{parentSession, message->sessionId};

        // 父侧通道关闭（父运行被取消）→ 取消传递给子 Agent，至多一次。
        std::atomic<bool> subCancelled{false};
        const auto cancelSubOnce = [&agent, &message, &subCancelled]() {
            if (subCancelled.exchange(true)) {
                return;
            }
            agent->Cancel(message->sessionId, message->requestId);
        };
        // 原版语义（CallSubAgent.cpp:43）：子 Agent 的流事件全部转发到父
        // 会话（interaction 追问可达 UI，增量输出对用户可见）。
        auto callback = [&](const std::shared_ptr<StreamData>& data) {
            if (data == nullptr) {
                return;
            }
            if (!EmitSubAgentChunk(*data)) {
                cancelSubOnce();
            }
        };

        const Response response = agent->Invoke(message, filter, callback);
        nlohmann::json reply = nlohmann::json::object();
        reply["errorCode"] = static_cast<int>(response.errorCode);
        reply["status"] = static_cast<int>(response.status);
        reply["message"] = response.message;
        return JsonCallReply(reply.dump());
    } catch (const std::exception& ex) {
        DeviceLog(6, std::string("[jiuwen-shim] agent delegate trampoline threw: ") + ex.what());
        return FailedJsonCall();
    } catch (...) {
        return FailedJsonCall();
    }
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
    try {
    if (serverInfo.empty()) {
        return ErrorCode::INVALID_PARAM;
    }
    openjiuwen_runtime* runtime = shim::EnsureRuntime();
    if (runtime == nullptr) {
        return ErrorCode::INVALID_PARAM;
    }
    // 双格式（check.md P4）：
    // - 旧格式 {"toolServers": {...}}（原版 ConfigParser wire）→ 适配层
    //   （上面 ApplyMcpSslNode / LegacyServerToMcpConfig）转成内核
    //   McpServerConfig 后逐服务器注册；
    // - 新格式（单服务器 McpServerConfig）→ 原样直传 capi（内核 serde 校验）。
    nlohmann::json parsed;
    try {
        parsed = nlohmann::json::parse(serverInfo);
    } catch (const std::exception& ex) {
        shim::DeviceLog(6, std::string("[jiuwen-shim] RegisterMCPServer: invalid JSON: ") + ex.what());
        return ErrorCode::SERVER_CONFIG_ERROR;
    }
    if (!parsed.is_object()) {
        shim::DeviceLog(6, "[jiuwen-shim] RegisterMCPServer: config must be a JSON object");
        return ErrorCode::SERVER_CONFIG_ERROR;
    }
    if (!parsed.contains("toolServers")) {
        shim::ErrorSlot err;
        if (openjiuwen_resource_register_mcp_server(runtime, shim::Jv(serverInfo), err.ptr())
            != OPENJIUWEN_STATUS_OK) {
            shim::DeviceLog(6, "[jiuwen-shim] RegisterMCPServer failed: " + err.Message());
            return ErrorCode::INVALID_PARAM;
        }
        return ErrorCode::SUCCESS;
    }
    if (!parsed["toolServers"].is_object() || parsed["toolServers"].empty()) {
        shim::DeviceLog(6, "[jiuwen-shim] RegisterMCPServer: missing or invalid toolServers");
        return ErrorCode::SERVER_CONFIG_ERROR;
    }
    // 顶层全局 sslConfig 作为每服务器缺省（原版同款两层合并）。
    bool gVerify = true;
    std::string gCaInfo;
    std::string gCert;
    std::string gKey;
    shim::ApplyMcpSslNode(parsed, gVerify, gCaInfo, gCert, gKey);
    for (const auto& entry : parsed["toolServers"].items()) {
        const std::string& serverName = entry.key();
        if (serverName.empty() || !entry.value().is_object()) {
            shim::DeviceLog(6, "[jiuwen-shim] RegisterMCPServer: invalid server entry '" + serverName + "'");
            return ErrorCode::SERVER_CONFIG_ERROR;
        }
        const nlohmann::json& server = entry.value();
        // 原版 McpServerConfig::IsValid：连接地址（url + endpoint）非空。
        const std::string serverPath =
            server.value("url", std::string()) + server.value("endpoint", std::string());
        if (serverPath.empty()) {
            shim::DeviceLog(6, "[jiuwen-shim] RegisterMCPServer: server '" + serverName + "' has no url");
            return ErrorCode::SERVER_CONFIG_ERROR;
        }
        // 启用状态：未启用的跳过（原版 GetActiveServers 只连 active 服务器）。
        if (!server.value("isActive", true)) {
            shim::DeviceLog(5, "[jiuwen-shim] RegisterMCPServer: skip inactive server '" + serverName + "'");
            continue;
        }
        const nlohmann::json config =
            shim::LegacyServerToMcpConfig(serverName, server, gVerify, gCaInfo, gCert, gKey);
        shim::ErrorSlot err;
        if (openjiuwen_resource_register_mcp_server(runtime, shim::Jv(config.dump()), err.ptr())
            != OPENJIUWEN_STATUS_OK) {
            shim::DeviceLog(6, "[jiuwen-shim] RegisterMCPServer('" + serverName + "') failed: " + err.Message());
            return ErrorCode::INVALID_PARAM;
        }
    }
    return ErrorCode::SUCCESS;
    } catch (const std::exception&) {
        return ErrorCode::SERVER_CONFIG_ERROR;
    }
}

ErrorCode ResourceManager::RegisterIntent(const std::string& intentInfo)
{
    if (intentInfo.empty()) {
        return ErrorCode::INVALID_PARAM;
    }
    openjiuwen_runtime* runtime = shim::EnsureRuntime();
    if (runtime == nullptr) {
        return ErrorCode::INVALID_PARAM;
    }
    // 真实现：意图配置转发 capi（intent.rs —— 一个意图一个工具，执行回调
    // IntentExecuteTrampoline 走 ArktsWrapper::invoke("intentExecute", ...)，
    // 对齐原版 ToolFactory::RegisterIntentTool + IntentCustomClient 路径）。
    shim::ErrorSlot err;
    if (openjiuwen_resource_register_intents(runtime, shim::Jv(intentInfo),
                                             shim::IntentExecuteTrampoline, nullptr, err.ptr())
        != OPENJIUWEN_STATUS_OK) {
        shim::DeviceLog(6, "[jiuwen-shim] RegisterIntent failed: " + err.Message());
        return ErrorCode::INVALID_PARAM;
    }
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterSkill(const SkillResourceConfig& skillConfig)
{
    openjiuwen_runtime* runtime = shim::EnsureRuntime();
    if (runtime == nullptr) {
        return ErrorCode::INVALID_PARAM;
    }
    nlohmann::json config = nlohmann::json::object();
    config["skillDirs"] = skillConfig.skillDirs;
    config["skillNames"] = skillConfig.skillNames;
    // skill 状态（目录扫描、去重、disabled 集合）由 capi 全局持有，重注册幂等，
    // 因此不落 shim 注册表、也不持 ShimMutex（避免持锁进入 C ABI）。
    shim::ErrorSlot err;
    if (openjiuwen_skill_register(runtime, shim::Jv(config.dump()), nullptr, err.ptr())
        != OPENJIUWEN_STATUS_OK) {
        shim::DeviceLog(6, "[jiuwen-shim] RegisterSkill failed: " + err.Message());
        return ErrorCode::INVALID_PARAM;
    }
    return ErrorCode::SUCCESS;
}

std::vector<SkillListItem> ResourceManager::ListSkills()
{
    std::vector<SkillListItem> items;
    shim::OwnedJsonRef out;
    shim::ErrorSlot err;
    if (openjiuwen_skill_list(out.ptr(), err.ptr()) != OPENJIUWEN_STATUS_OK) {
        shim::DeviceLog(6, "[jiuwen-shim] ListSkills failed: " + err.Message());
        return items;
    }
    const nlohmann::json list = out.Parse();
    if (!list.is_array()) {
        return items;
    }
    for (const auto& item : list) {
        SkillListItem entry;
        entry.name = item.value("name", std::string());
        entry.description = item.value("description", std::string());
        entry.enabled = item.value("enabled", true);
        if (!entry.name.empty()) {
            items.push_back(std::move(entry));
        }
    }
    return items;
}

bool ResourceManager::SetSkillEnabled(const std::string& name, bool enabled)
{
    shim::ErrorSlot err;
    if (openjiuwen_skill_set_enabled(shim::Sv(name), enabled ? 1 : 0, err.ptr())
        != OPENJIUWEN_STATUS_OK) {
        shim::DeviceLog(6, "[jiuwen-shim] SetSkillEnabled('" + name + "') failed: " + err.Message());
        return false;
    }
    return true;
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
    openjiuwen_runtime* runtime = shim::EnsureRuntime();
    if (runtime == nullptr) {
        return ErrorCode::INVALID_PARAM;
    }
    // 本地表：AddAgents 的存在性校验依据（原版 SubagentFactory 同款职责）。
    {
        std::lock_guard<std::mutex> lock(shim::ShimMutex());
        shim::AgentCreators()[agentInfo.name] = shim::AgentEntry{agentInfo, creator};
    }
    // 真实现：子智能体挂成“委派工具”（agent_delegate.rs，名字 = 智能体名）。
    // 模型调用该工具时经 AgentExecuteTrampoline 回到宿主：creator 建子
    // Agent → 独立会话同步 Invoke → Response JSON。重注册同名即替换。
    auto* trampoline = new shim::AgentTrampolineData();
    trampoline->name = agentInfo.name;
    trampoline->creator = creator;
    nlohmann::json card = nlohmann::json::object();
    card["name"] = agentInfo.name;
    card["description"] = agentInfo.description;
    shim::ErrorSlot err;
    if (openjiuwen_resource_register_agent_delegate(runtime, shim::Jv(card.dump()),
                                                    shim::AgentExecuteTrampoline, trampoline, err.ptr())
        != OPENJIUWEN_STATUS_OK) {
        delete trampoline;
        shim::DeviceLog(6, "[jiuwen-shim] RegisterAgent('" + agentInfo.name +
                               "') failed: " + err.Message());
        return ErrorCode::INVALID_PARAM;
    }
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterModel(const std::string& name,
                                         std::function<std::unique_ptr<jiuwen::BaseModel>(
                                             const jiuwen::ModelConfig&)> creator)
{
    if (name.empty() || !creator) {
        return ErrorCode::INVALID_PARAM;
    }
    // 真实现：宿主 BaseModel 经 trampoline 实现内核 ModelClientFactory SPI
    // （model_provider.rs）。AgentConfig.modelConfig.conf 的 "client_provider"
    // 字段引用此名字；wire 对齐原版 LLMComponent 的 content map（messages +
    // 可选 tools）。userdata 进程生命周期持有。流式入口把 Invoke 的流回调
    // （content, index, StreamCode）透传给 Rust 侧——宿主模型的增量不再被
    // 单 chunk 降级（check.md P5）；非流式 trampoline 保持原行为。
    auto* trampoline = new shim::ModelTrampolineData();
    trampoline->name = name;
    trampoline->creator = std::move(creator);
    shim::ErrorSlot err;
    if (openjiuwen_resource_register_model_provider_stream(
            shim::Sv(name), shim::ModelInvokeTrampoline, shim::ModelStreamTrampoline, trampoline,
            err.ptr())
        != OPENJIUWEN_STATUS_OK) {
        delete trampoline;
        shim::DeviceLog(6, "[jiuwen-shim] RegisterModel('" + name + "') failed: " + err.Message());
        return ErrorCode::INVALID_PARAM;
    }
    std::lock_guard<std::mutex> lock(shim::ShimMutex());
    shim::HostModelProviders().insert(name);
    return ErrorCode::SUCCESS;
}

ErrorCode ResourceManager::RegisterDB(const std::string& name,
                                      std::function<std::shared_ptr<jiuwen::BaseDB>(
                                          const jiuwen::DBConfig&)> creator)
{
    if (name.empty() || !creator) return ErrorCode::INVALID_PARAM;
    std::lock_guard<std::mutex> lock(shim::ShimMutex());
    shim::DBCreators()[name] = std::move(creator);
    return ErrorCode::SUCCESS;
}

} // namespace jiuwen
