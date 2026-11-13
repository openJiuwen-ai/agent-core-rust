/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Agent 桥：jiuwen::Agent → capi react agent。
 * - AgentController（shim 内部类，头文件仅前置声明）持有配置与懒建的
 *   capi agent 句柄；
 * - Invoke：Request → capi stream → 旧协议 StreamData 回调；
 * - InvokeWorkflow：查 WorkflowCreators → 每次建新图 → RunWorkflowShim；
 * - AddTools/AddWorkflows：capi 侧按名挂载已注册工具（workflow 以工具形态）；
 * - AddAgents：查 shim 注册表校验后挂载“委派工具”（RegisterAgent 注册，
 *   名字 = 智能体名）；
 * - DeleteMemory：清理会话上下文，或调用注册的宿主 DB 删除长期记忆。
 */
#include "shim_detail.h"
#include "openjiuwen/matcher.h"

#include <algorithm>
#include <cstdio>

namespace jiuwen {

namespace {

struct PendingInteraction {
    std::weak_ptr<AgentController> controller;
    std::string sessionId;
};

std::mutex& PendingInteractionMutex()
{
    static std::mutex mutex;
    return mutex;
}

std::unordered_map<std::string, PendingInteraction>& PendingInteractions()
{
    static std::unordered_map<std::string, PendingInteraction> pending;
    return pending;
}

// ===== 子 Agent 委派登记表（check.md P6） =====
// {父会话 → {子会话 → (子 Agent, 子请求)}}；Agent::Cancel 据此传递取消。

struct DelegationEntry {
    std::weak_ptr<Agent> agent;
    std::string subSessionId;
    std::string subRequestId;
};

std::mutex& DelegationMutex()
{
    static std::mutex mutex;
    return mutex;
}

std::unordered_map<std::string, std::unordered_map<std::string, DelegationEntry>>&
SessionDelegations()
{
    static std::unordered_map<std::string, std::unordered_map<std::string, DelegationEntry>> table;
    return table;
}

struct StreamGuard {
    openjiuwen_agent_stream* stream;
    ~StreamGuard() { if (stream != nullptr) openjiuwen_agent_stream_free(stream); }
};

struct EventGuard {
    openjiuwen_stream_event* event;
    ~EventGuard() { openjiuwen_agent_stream_event_free(event); }
};

struct PendingGuard {
    std::vector<std::string> ids;
    ~PendingGuard()
    {
        std::lock_guard<std::mutex> lock(PendingInteractionMutex());
        for (const auto& id : ids) PendingInteractions().erase(id);
    }
};

void EmitStream(const StreamFilter& filter,
                const std::function<void(const std::shared_ptr<StreamData>&)>& callback,
                StreamCode code, const nlohmann::json& payload,
                const std::unordered_map<std::string,std::string>& headers)
{
    if (!callback) return;
    auto data = std::make_shared<StreamData>();
    data->modes = {StreamMode::OUTPUT};
    data->code = static_cast<int>(code);
    data->payload = payload.dump();
    data->headers = headers;
    if (shim::MatchesStreamFilter(filter, *data)) callback(data);
}

} // namespace

namespace shim {

// ===== 待回填交互登记表（shim_detail.h 声明） =====
// 表本体在上面的匿名命名空间：Agent 流（Invoke 的 interaction chunk）与
// 组件流（component_bridge 的 InteractionEmitTrampoline）共用，是
// SubmitUserInputResponse 唯一的路由依据。

void RegisterPendingInteraction(const std::string& interactionId,
                                const std::weak_ptr<AgentController>& controller,
                                const std::string& sessionId)
{
    std::lock_guard<std::mutex> lock(PendingInteractionMutex());
    PendingInteractions()[interactionId] = PendingInteraction{controller, sessionId};
}

void ErasePendingInteractions(const std::vector<std::string>& interactionIds)
{
    std::lock_guard<std::mutex> lock(PendingInteractionMutex());
    for (const std::string& id : interactionIds) {
        PendingInteractions().erase(id);
    }
}

// ===== 子 Agent 委派登记表（shim_detail.h 声明） =====

void RegisterAgentDelegation(const std::string& parentSessionId, const std::weak_ptr<Agent>& agent,
                             const std::string& subSessionId, const std::string& subRequestId)
{
    if (parentSessionId.empty()) {
        return; // 非会话态调用（无通道）：无从取消，不登记。
    }
    std::lock_guard<std::mutex> lock(DelegationMutex());
    SessionDelegations()[parentSessionId][subSessionId] =
        DelegationEntry{agent, subSessionId, subRequestId};
}

void EraseAgentDelegation(const std::string& parentSessionId, const std::string& subSessionId)
{
    if (parentSessionId.empty()) {
        return;
    }
    std::lock_guard<std::mutex> lock(DelegationMutex());
    const auto it = SessionDelegations().find(parentSessionId);
    if (it == SessionDelegations().end()) {
        return;
    }
    it->second.erase(subSessionId);
    if (it->second.empty()) {
        SessionDelegations().erase(it);
    }
}

void CancelSessionDelegations(const std::string& parentSessionId)
{
    if (parentSessionId.empty()) {
        return;
    }
    // 先拷贝出表再取消：Agent::Cancel 可能较慢，不能持锁调用。
    std::vector<DelegationEntry> targets;
    {
        std::lock_guard<std::mutex> lock(DelegationMutex());
        const auto it = SessionDelegations().find(parentSessionId);
        if (it == SessionDelegations().end()) {
            return;
        }
        for (const auto& entry : it->second) {
            targets.push_back(entry.second);
        }
    }
    for (const DelegationEntry& entry : targets) {
        const std::shared_ptr<Agent> agent = entry.agent.lock();
        if (agent == nullptr) {
            continue;
        }
        // 取消传递（check.md P6）：等价原版 CallSubAgent::Stop 的
        // localSubAgent_->Cancel(子会话, 子请求)。子 Agent 自己的委派
        //（孙代）在其 Cancel 内递归取消。
        agent->Cancel(entry.subSessionId, entry.subRequestId);
    }
}

} // namespace shim

// shim 内部实现（头文件仅前置声明 class AgentController）。
class AgentController {
public:
    explicit AgentController(std::shared_ptr<AgentConfig> config) : config_(std::move(config)) {}

    ~AgentController()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        for (openjiuwen_prompt_hook* hook : hooks_) {
            openjiuwen_prompt_hook_free(hook);
        }
        hooks_.clear();
        if (agent_ != nullptr) {
            openjiuwen_react_agent_free(agent_);
            agent_ = nullptr;
        }
    }

    const AgentConfig& config() const
    {
        return *config_;
    }

    // 懒建：runtime + card + configure + prompt hook 快照。
    openjiuwen_react_agent* EnsureAgent(std::string* error)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (agent_ != nullptr) {
            return agent_;
        }
        openjiuwen_runtime* runtime = shim::EnsureRuntime();
        if (runtime == nullptr) {
            if (error != nullptr) {
                *error = "shim: failed to create capi runtime";
            }
            return nullptr;
        }
        openjiuwen_agent_card card{};
        card.struct_size = sizeof(card);
        card.id = shim::Sv(config_->id);
        card.name = shim::Sv(config_->name);
        card.description = shim::Sv(config_->description);

        shim::ErrorSlot err;
        if (openjiuwen_react_agent_new(runtime, &card, &agent_, err.ptr()) != OPENJIUWEN_STATUS_OK) {
            if (error != nullptr) {
                *error = "openjiuwen_react_agent_new failed: " + err.Message();
            }
            agent_ = nullptr;
            return nullptr;
        }
        // AgentConfig → ReActAgentConfig JSON。
        // Rust ensure_llm 的硬要求（react_agent.rs:287）：model_client_config 必须
        // 给，否则首次调用报 "model_client_config is required"；model_config_obj
        // 缺省为空对象——这里显式给全，真机语音链路依赖它。
        // tvservice 旧内核语义 → Rust 引擎语义的三处换算：
        // 1) apiKey：AgentConfigLoader::NormalizeApiKey 会加 "Bearer " 前缀，
        //    Rust 客户端（client.rs）自行拼 Authorization 头 → 必须剥前缀防双拼；
        // 2) apiBase：设备配置是完整 URL（…/v1/chat/completions），Rust 客户端
        //    做 format!("{}/chat/completions", api_base) → 必须传 base；
        // 3) formatType（DASHSCOPE/OPENAI/DEEPSEEK/GLM）实际全是 OpenAI 兼容
        //    REST 端点 → provider 统一 "openai"（Rust 侧大小写不敏感校验）。
        std::string apiKey = config_->modelConfig.apiKey;
        if (apiKey.rfind("Bearer ", 0) == 0) {
            apiKey.erase(0, 7);
        }
        std::string apiBase = config_->modelConfig.apiBase;
        static const std::string kChatSuffix = "/chat/completions";
        if (apiBase.size() > kChatSuffix.size() &&
            apiBase.compare(apiBase.size() - kChatSuffix.size(), kChatSuffix.size(), kChatSuffix) == 0) {
            apiBase.erase(apiBase.size() - kChatSuffix.size());
        }

        // provider：conf["model_provider"] 显式指定时透传（引用宿主
        // RegisterModel 注册的 provider 名，内核按名查 ModelClientFactory
        // 注册表）；缺省 "openai"（设备模型实际全是 OpenAI 兼容端点）。
        std::string provider = "openai";
        const auto providerIt = config_->modelConfig.conf.find("model_provider");
        if (providerIt != config_->modelConfig.conf.end()) {
            const std::string custom = shim::AnyValueToString(providerIt->second);
            if (!custom.empty()) {
                provider = custom;
            }
        }

        const bool hostProvider = shim::HasHostModelProvider(provider);
        if (hostProvider) {
            apiKey = config_->modelConfig.apiKey;
            apiBase = config_->modelConfig.apiBase;
        }
        nlohmann::json configure = nlohmann::json::object();
        if (!apiKey.empty()) {
            configure["api_key"] = apiKey;
        }
        if (!apiBase.empty()) {
            configure["api_base"] = apiBase;
        }
        std::string modelName;
        const auto modelIt = config_->modelConfig.conf.find("model");
        if (modelIt != config_->modelConfig.conf.end()) {
            modelName = shim::AnyValueToString(modelIt->second);
            if (!modelName.empty()) {
                configure["model_name"] = modelName;
            }
        }
        configure["model_provider"] = provider;
        configure["max_iterations"] = config_->maxTurn;
        // ensure_llm 建客户端必需（缺失即真机报错的那一项）。宿主 provider
        // （模型在宿主进程内）可能没有 api_key/api_base，也必须给。
        if (!apiBase.empty() || !apiKey.empty() || provider != "openai") {
            configure["model_client_config"] = nlohmann::json{
                {"client_id", config_->id},
                {"client_provider", provider},
                {"api_key", apiKey},
                {"api_base", apiBase},
            };
        }
        // ReAct 建请求体用：conf 整体透传——"model" 键经 serde alias 映射到
        // model_name；top_k/enable_thinking 等经 extra_fields flatten 进请求体
        // （qwen 兼容端点合法）；model_provider 是元数据，剔除不进请求体。
        nlohmann::json modelObj = nlohmann::json::object();
        for (const auto& kv : config_->modelConfig.conf) {
            if (kv.first == "model_provider") {
                continue;
            }
            modelObj[kv.first] = shim::AnyValueToJson(kv.second);
        }
        if (!modelName.empty() && !modelObj.contains("model") && !modelObj.contains("model_name")) {
            modelObj["model_name"] = modelName;
        }
        if (hostProvider) {
            modelObj["_legacy_format_type"] = static_cast<int>(config_->modelConfig.formatType);
            modelObj["model_provider"] = provider;
        }
        auto system = config_->promptTemplates.find("system");
        if (system != config_->promptTemplates.end()) {
            configure["prompt_template"] = nlohmann::json::array({{{"role", "system"}, {"content", system->second}}});
        }
        if (!modelObj.empty()) {
            configure["model_config_obj"] = modelObj;
        }
        if (openjiuwen_react_agent_configure(agent_, shim::Jv(configure.dump()), err.ptr()) !=
            OPENJIUWEN_STATUS_OK) {
            if (error) *error = err.Message();
            openjiuwen_react_agent_free(agent_);
            agent_ = nullptr;
            return nullptr;
        }
        // One dispatcher consults the current global hook table on every
        // model call, so register/clear also affect existing Agent instances.
        openjiuwen_prompt_hook_callbacks callbacks{};
        callbacks.struct_size = sizeof(callbacks);
        callbacks.before_model_call = &HookBeforeModelCall;
        openjiuwen_prompt_hook* hook = nullptr;
        if (openjiuwen_prompt_hook_register(agent_, &callbacks, &hook, err.ptr()) == OPENJIUWEN_STATUS_OK) {
            hooks_.push_back(hook);
        } else {
            if (error) *error = err.Message();
            openjiuwen_react_agent_free(agent_);
            agent_ = nullptr;
        }
        return agent_;
    }

private:
    AgentController(const AgentController&) = delete;
    AgentController& operator=(const AgentController&) = delete;

    static openjiuwen_status HookBeforeModelCall(void*, openjiuwen_json_view inputs,
                                                 openjiuwen_owned_json* output, openjiuwen_error* error)
    {
        try {
            auto modelInputs = nlohmann::json::parse(shim::ToString(inputs));
            if (!modelInputs.is_object() || !modelInputs.contains("messages") ||
                !modelInputs["messages"].is_array()) return OPENJIUWEN_STATUS_OK;
            const std::string requestId = modelInputs.value("request_id", std::string());
            for (const auto& hook : shim::SnapshotPromptHooks()) {
                if (!hook) continue;
                try {
                    for (const auto& message : hook->BuildExtraMessages(requestId)) {
                        if (message) modelInputs["messages"].push_back({{"role",message->role},{"content",message->content}});
                    }
                } catch (...) { shim::DeviceLog(5, "[jiuwen-shim] prompt hook threw"); }
            }
            // A skill disabled during a running turn must disappear from the
            // next model request, even though the loop took a tool snapshot.
            std::unordered_set<std::string> disabled;
            for (const auto& skill : ResourceManager::ListSkills()) {
                if (!skill.enabled) disabled.insert("skill_" + skill.name);
            }
            if (modelInputs.contains("tools") && modelInputs["tools"].is_array()) {
                auto& tools = modelInputs["tools"];
                tools.erase(std::remove_if(tools.begin(), tools.end(), [&](const auto& tool) {
                    const auto& function = tool.contains("function") ? tool["function"] : tool;
                    return disabled.count(function.value("name", std::string())) != 0;
                }), tools.end());
            }
            return shim::WriteJson(modelInputs.dump(), output, error);
        } catch (...) { return OPENJIUWEN_STATUS_OK; }
    }

public:
    bool RefreshSkills(std::string* error)
    {
        auto* agent = EnsureAgent(error);
        if (!agent) return false;
        std::lock_guard<std::mutex> lock(mutex_);
        std::unordered_set<std::string> enabled;
        for (const auto& skill : ResourceManager::ListSkills()) {
            if (skill.enabled) enabled.insert("skill_" + skill.name);
        }
        if (enabled == skillTools_) return true;
        shim::ErrorSlot err;
        for (const auto& name : skillTools_) {
            if (!enabled.count(name) && openjiuwen_react_agent_remove_tool(agent, shim::Sv(name), err.ptr()) != OPENJIUWEN_STATUS_OK) {
                if (error) *error = err.Message();
                return false;
            }
        }
        for (const auto& name : enabled) {
            if (openjiuwen_react_agent_add_registered_tool(agent, shim::Sv(name), err.ptr()) != OPENJIUWEN_STATUS_OK) {
                if (error) *error = err.Message();
                return false;
            }
        }
        skillTools_ = std::move(enabled);
        return true;
    }

private:
    std::unordered_set<std::string> skillTools_;
    std::shared_ptr<AgentConfig> config_;
    mutable std::mutex mutex_;
    openjiuwen_react_agent* agent_{nullptr};
    std::vector<openjiuwen_prompt_hook*> hooks_;
};

Agent::Agent(const std::shared_ptr<AgentConfig>& config)
{
    if (!config) throw std::invalid_argument("agent config is null");
    if (!config->skillDirs.empty()) {
        SkillResourceConfig skills;
        skills.skillDirs = config->skillDirs;
        if (ResourceManager::RegisterSkill(skills) != ErrorCode::SUCCESS)
            throw std::invalid_argument("invalid agent skill directories");
    }
    agentController_ = std::make_shared<AgentController>(std::make_shared<AgentConfig>(*config));
}

Response Agent::Invoke(const std::shared_ptr<Request>& message, const StreamFilter& filter,
                       const std::function<void(const std::shared_ptr<StreamData>&)>& callback) const
{
    return InvokeWithContext(message, filter, callback, "[]");
}

Response Agent::CommitExternalTurn(const std::string& sessionId, const std::string& turnJson) const
{
    Response response;
    response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
    response.status = TaskStatus::FAILED;
    std::string error;
    auto* agent = agentController_->EnsureAgent(&error);
    if (!agent) { response.message = error; return response; }
    shim::ErrorSlot err;
    openjiuwen_owned_json output{};
    const auto rc = openjiuwen_react_agent_commit_external_turn(agent, shim::Sv(sessionId),
        shim::Jv(turnJson), &output, err.ptr());
    if (rc == OPENJIUWEN_STATUS_OK) {
        response.errorCode = ErrorCode::SUCCESS;
        response.status = TaskStatus::SUCCESS;
        response.message.assign(reinterpret_cast<const char*>(output.data), output.size);
    } else { response.message = err.Message(); }
    openjiuwen_owned_json_free(&output);
    return response;
}

Response Agent::InvokeWithContext(const std::shared_ptr<Request>& message, const StreamFilter& filter,
                       const std::function<void(const std::shared_ptr<StreamData>&)>& callback,
                       const std::string& messagesJson) const try
{
    Response response;
    response.errorCode = ErrorCode::REQUEST_IS_NULL;
    response.status = TaskStatus::FAILED;
    if (message == nullptr) {
        response.message = "request is null";
        return response;
    }
    if (message->sessionId.empty()) {
        response.errorCode = ErrorCode::SESSION_ID_IS_EMPTY;
        response.message = "sessionId is empty";
        return response;
    }
    std::string error;
    openjiuwen_react_agent* agent = agentController_->EnsureAgent(&error);
    if (agent == nullptr) {
        response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
        response.message = error;
        return response;
    }
    if (!agentController_->RefreshSkills(&error)) {
        response.errorCode = ErrorCode::GET_TOOL_INFO_FAILED;
        response.message = error;
        return response;
    }
    // Request → inputs JSON
    nlohmann::json inputs = nlohmann::json::object();
    inputs["query"] = message->query;
    inputs["request_id"] = message->requestId;
    inputs["task_id"] = message->requestId;
    inputs["session_id"] = message->sessionId;
    nlohmann::json requestInputs = nlohmann::json::object();
    for (const auto& entry : message->inputs) {
        requestInputs[entry.first] = shim::AnyValueToJson(entry.second);
    }
    inputs["inputs"] = requestInputs;
    nlohmann::json files = nlohmann::json::array();
    for (const std::shared_ptr<MultimodalFile>& file : message->multimodalFiles) {
        if (file == nullptr) {
            continue;
        }
        nlohmann::json encoded = nlohmann::json::object();
        encoded["type"] = static_cast<int>(file->type);
        if (const auto* url = std::get_if<std::string>(&file->source)) {
            encoded["url"] = *url;
        } else if (const auto* base64 = std::get_if<Base64Source>(&file->source)) {
            encoded["media_format"] = base64->mediaFormat;
            encoded["base64"] = base64->base64Data;
        }
        files.push_back(encoded);
    }
    inputs["multimodal_files"] = files;

    openjiuwen_invoke_options options{};
    options.struct_size = sizeof(options);
    options.session_id = shim::Sv(message->sessionId);
    options.timeout_ms = 0; // 不超时（与旧 Invoke 的阻塞语义一致）

    openjiuwen_agent_stream* rawStream = nullptr;
    shim::ErrorSlot err;
    const openjiuwen_status status =
        messagesJson == "[]"
            ? openjiuwen_react_agent_stream(agent, shim::Jv(inputs.dump()), &options, &rawStream, err.ptr())
            : openjiuwen_react_agent_stream_with_context(agent, shim::Jv(inputs.dump()), &options,
                shim::Jv(messagesJson), &rawStream, err.ptr());
    if (status != OPENJIUWEN_STATUS_OK) {
        response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
        response.message = err.Message().empty() ? ("react agent invoke failed with status " +
                                                     std::to_string(static_cast<int>(status)))
                                                 : err.Message();
        return response;
    }
    StreamGuard streamGuard{rawStream};
    PendingGuard pendingGuard;

    const std::unordered_map<std::string,std::string> headers = {
        {"sessionId", message->sessionId}, {"requestId", message->requestId}, {"agentId", agentController_->config().id}};
    std::string finalOutput;
    while (true) {
        openjiuwen_stream_event rawEvent{};
        EventGuard eventGuard{&rawEvent};
        const openjiuwen_status pollStatus =
            openjiuwen_agent_stream_poll(rawStream, 200, &rawEvent, err.ptr());
        if (pollStatus == OPENJIUWEN_STATUS_TIMEOUT) {
            continue;
        }
        if (pollStatus == OPENJIUWEN_STATUS_CLOSED) {
            response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
            response.message = "agent stream closed before completion";
            return response;
        }
        if (pollStatus != OPENJIUWEN_STATUS_OK) {
            response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
            response.message = err.Message().empty() ? ("agent stream poll failed with status " +
                                                         std::to_string(static_cast<int>(pollStatus)))
                                                     : err.Message();
            return response;
        }

        shim::OwnedJsonRef eventPayload;
        if (eventGuard.event->payload.data != nullptr && eventGuard.event->payload.size > 0) {
            *eventPayload.ptr() = rawEvent.payload;
            rawEvent.payload = {};
        }
        const nlohmann::json payload = eventPayload.Parse();

        if (rawEvent.type == OPENJIUWEN_STREAM_EVENT_CHUNK) {
            const std::string chunkType = payload.value("type", std::string());
            const nlohmann::json body =
                payload.contains("payload") && payload["payload"].is_object() ? payload["payload"]
                                                                               : nlohmann::json::object();
            if (chunkType == "host_stream") {
                auto data = std::make_shared<StreamData>();
                data->payload = body.value("payload", std::string());
                data->code = body.value("code", 0);
                if (body.contains("modes")) data->modes = body["modes"].get<std::vector<StreamMode>>();
                if (body.contains("headers")) data->headers = body["headers"].get<std::unordered_map<std::string,std::string>>();
                if (callback && shim::MatchesStreamFilter(filter, *data)) callback(data);
            } else if (chunkType == "llm_output") {
                const std::string content = body.value("content", std::string());
                if (!content.empty()) {
                    nlohmann::json assistant = nlohmann::json::object();
                    assistant["type"] = "assistant";
                    assistant["content"] = content;
                    EmitStream(filter, callback, StreamCode::PARTIAL_CONTENT, assistant, headers);
                }
            } else if (chunkType == "llm_usage") {
                // 每次 LLM 调用一个 chunk（input_tokens / output_tokens）。
                // 入本地账本供 SummarizeTask 汇总 token 统计（键 = requestId =
                // task_id，与 trace 键一致），对齐旧 LLMTrace 的统计口径。
                const int64_t inputTokens = body.value("input_tokens", static_cast<int64_t>(0));
                const int64_t outputTokens = body.value("output_tokens", static_cast<int64_t>(0));
                if (inputTokens > 0 || outputTokens > 0) {
                    shim::RecordLlmUsage(message->requestId, inputTokens, outputTokens);
                }
            } else if (chunkType == "interaction") {
                nlohmann::json data = body;
                // 旧协议 inputType 是数字字符串（前端 atoi），capi 侧是枚举名。
                const nlohmann::json rawInputType = data.contains("inputType") ? data["inputType"]
                                                                               : nlohmann::json("TEXT");
                int inputType = 0;
                if (rawInputType.is_number_integer()) {
                    inputType = rawInputType.get<int>();
                } else if (rawInputType.is_string()) {
                    const std::string name = rawInputType.get<std::string>();
                    inputType = (name == "CHOICE" || name == "1") ? 1 :
                        ((name == "NUMERIC" || name == "2") ? 2 : ((name == "PHOTO" || name == "3") ? 3 : 0));
                }
                data["inputType"] = std::to_string(inputType);
                const std::string interactionId = data.value("interactionId", std::string());
                if (!interactionId.empty()) {
                    bool inserted = false;
                    {
                        std::lock_guard<std::mutex> lock(PendingInteractionMutex());
                        // insert-if-absent（check.md P6）：子 Agent 委派的交互先由
                        // 子侧 Invoke 循环登记（子 controller + 子会话），事件转发
                        // 到父会话后这里不覆盖——SubmitUserInputResponse 才能按子
                        // 会话路由回填。本会话自己的交互照常登记。
                        if (PendingInteractions().find(interactionId) == PendingInteractions().end()) {
                            PendingInteractions()[interactionId] =
                                PendingInteraction{agentController_, message->sessionId};
                            inserted = true;
                        }
                    }
                    // 只清理本循环登记的条目：子侧条目由子 Agent 自己的
                    // PendingGuard 负责。
                    if (inserted) {
                        pendingGuard.ids.push_back(interactionId);
                    }
                    nlohmann::json interaction = nlohmann::json::object();
                    interaction["type"] = "interaction";
                    interaction["data"] = data;
                    EmitStream(filter, callback, StreamCode::PARTIAL_CONTENT, interaction, headers);
                } else {
                    shim::DeviceLog(6, "[jiuwen-shim] interaction chunk without interactionId");
                }
            }
            continue;
        }

        if (rawEvent.type == OPENJIUWEN_STREAM_EVENT_COMPLETED) {
            finalOutput = payload.is_object() ? payload.value("output", payload.dump()) : payload.dump();
            // 终态事件不重复正文：tvservice 已从 PARTIAL_CONTENT 拼装过流式内容。
            nlohmann::json end = nlohmann::json::object();
            end["type"] = "assistant";
            end["content"] = "";
            EmitStream(filter, callback, StreamCode::MESSAGE_END, end, headers);
            response.errorCode = ErrorCode::SUCCESS;
            response.status = TaskStatus::SUCCESS;
            response.message = finalOutput;
            return response;
        }

        if (rawEvent.type == OPENJIUWEN_STREAM_EVENT_CANCELLED) {
            response.errorCode = ErrorCode::STOP_TASK_FAILED;
            response.status = TaskStatus::CANCELLED;
            response.message = payload.value("message", std::string("agent run cancelled"));
            return response;
        }

        response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
        response.status = TaskStatus::FAILED;
        response.message = payload.value("message", std::string("agent run failed"));
        return response;
    }
}

catch (const std::exception& ex) { return {ErrorCode::EXECUTE_TASK_FAILED, TaskStatus::FAILED, ex.what()}; }
catch (...) { return {ErrorCode::EXECUTE_TASK_FAILED, TaskStatus::FAILED, "agent callback threw"}; }

Response Agent::InvokeWorkflow(const std::shared_ptr<WorkflowRequest>& request, const StreamFilter& filter,
                               const std::function<void(const std::shared_ptr<StreamData>&)>& callback) const try
{
    Response response;
    response.errorCode = ErrorCode::INVALID_PARAM;
    response.status = TaskStatus::FAILED;
    if (request == nullptr) {
        response.message = "request is null";
        return response;
    }
    if (request->workflowId.empty()) {
        response.message = "workflowId is empty";
        return response;
    }
    // The supplied CloudEdgeCollab::WorkflowRemoteExecute is also an empty
    // successful result. Keep remote requests from accidentally running locally.
    if (request->runOnCloud) return Response{ErrorCode::SUCCESS, TaskStatus::SUCCESS, ""};
    // 1) 查已注册的 workflow creator（RegisterWorkflow 登记）
    std::function<std::shared_ptr<Workflow>()> creator;
    {
        std::lock_guard<std::mutex> lock(shim::ShimMutex());
        const auto it = shim::WorkflowCreators().find(request->workflowId);
        if (it != shim::WorkflowCreators().end()) {
            creator = it->second.creator;
        }
    }
    if (!creator) {
        response.errorCode = ErrorCode::GET_WORKFLOW_INFO_FAILED;
        response.message = "workflow '" + request->workflowId + "' is not registered";
        return response;
    }
    // 2) 每次调用建新图（对齐旧 WorkflowFactory：组件实例全新）
    const std::shared_ptr<Workflow> workflow = creator();
    if (workflow == nullptr) {
        response.errorCode = ErrorCode::GET_WORKFLOW_INFO_FAILED;
        response.message = "creator for workflow '" + request->workflowId + "' returned null";
        return response;
    }
    // 3) user inputs = request->inputs
    nlohmann::json userInputs = nlohmann::json::object();
    for (const auto& entry : request->inputs) {
        userInputs[entry.first] = shim::AnyValueToJson(entry.second);
    }
    // 4) 执行（RunState + 组件流作用域由 RunWorkflowShim 压栈；流回调透传
    //    给组件的 StreamOutput / WaitForUserInput 作投递终点；controller 传入
    //    供组件交互登记 PendingInteractions —— SubmitUserInputResponse 据表
    //    路由回填，check.md P2c）
    const AgentConfig& agentConfig = agentController_->config();
    if (!request->workflowVersion.empty() && request->workflowVersion != workflow->GetWorkflowConfig().version) {
        response.errorCode = ErrorCode::GET_WORKFLOW_INFO_FAILED;
        response.message = "workflow version is not registered";
        return response;
    }
    auto execution = std::make_shared<shim::WorkflowExecution>();
    execution->agentId = agentConfig.id;
    execution->agentVersion = agentConfig.version;
    execution->sessionId = request->sessionId;
    execution->requestId = request->requestId;
    auto emit = [callback, filter](const std::shared_ptr<StreamData>& data) {
        if (callback && data && shim::MatchesStreamFilter(filter, *data)) callback(data);
    };
    const shim::WorkflowRunResult run = shim::RunWorkflowShim(workflow, userInputs, agentConfig.id,
                                                              agentConfig.name, request->sessionId,
                                                              emit, agentController_, execution);
    // 5) 回调 + Response
    if (callback) {
        auto data = std::make_shared<StreamData>();
        data->modes = {StreamMode::OUTPUT};
        data->code = static_cast<int>(StreamCode::MESSAGE_END);
        data->payload = run.ok ? run.output.dump() : run.error;
        data->headers = {{"agentId", agentConfig.id}, {"sessionId", request->sessionId},
                         {"requestId", request->requestId}, {"workflowId", request->workflowId}};
        emit(data);
    }
    if (run.ok) {
        response.errorCode = ErrorCode::SUCCESS;
        response.status = TaskStatus::SUCCESS;
        response.message = run.output.dump();
    } else {
        response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
        if (run.cancelled) response.status = TaskStatus::CANCELLED;
        response.message = run.error;
    }
    return response;
}

catch (const std::exception& ex) { return {ErrorCode::EXECUTE_TASK_FAILED, TaskStatus::FAILED, ex.what()}; }
catch (...) { return {ErrorCode::EXECUTE_TASK_FAILED, TaskStatus::FAILED, "workflow callback threw"}; }

Response Agent::Cancel(const std::string& sessionId, const std::string& requestId) const
{
    Response response;
    if (shim::CancelWorkflow(agentController_->config().id, sessionId, requestId)) {
        shim::CancelSessionDelegations(sessionId);
        return Response{ErrorCode::SUCCESS, TaskStatus::SUCCESS, ""};
    }
    std::string error;
    openjiuwen_react_agent* agent = agentController_->EnsureAgent(&error);
    if (agent == nullptr) {
        response.errorCode = ErrorCode::STOP_TASK_FAILED;
        response.status = TaskStatus::FAILED;
        response.message = error;
        return response;
    }
    shim::ErrorSlot err;
    const openjiuwen_status status =
        openjiuwen_react_agent_cancel(agent, shim::Sv(requestId), shim::Sv(sessionId), err.ptr());
    if (status == OPENJIUWEN_STATUS_OK) {
        response.errorCode = ErrorCode::SUCCESS;
        response.status = TaskStatus::SUCCESS;
    } else {
        response.errorCode = ErrorCode::STOP_TASK_FAILED;
        response.status = TaskStatus::FAILED;
        response.message = err.Message();
    }
    // 取消传递（check.md P6）：本会话名下仍在运行的子 Agent 委派一并取消
    //（等价原版 CallSubAgent::Stop 的子任务取消路径）。
    shim::CancelSessionDelegations(sessionId);
    return response;
}

ErrorCode Agent::AddTools(const std::vector<std::string>& toolNames)
{
    std::string error;
    openjiuwen_react_agent* agent = agentController_->EnsureAgent(&error);
    if (agent == nullptr) {
        return ErrorCode::EXECUTE_TASK_FAILED;
    }
    if (!agentController_->RefreshSkills(&error)) return ErrorCode::GET_TOOL_INFO_FAILED;
    for (const std::string& name : toolNames) {
        if (name.empty()) {
            return ErrorCode::TOOL_NAME_IS_EMPTY;
        }
        shim::ErrorSlot err;
        if (openjiuwen_react_agent_add_registered_tool(agent, shim::Sv(name), err.ptr()) !=
            OPENJIUWEN_STATUS_OK) {
            shim::DeviceLog(6, "[jiuwen-shim] add_registered_tool('" + name + "') failed: " + err.Message());
            return ErrorCode::GET_TOOL_INFO_FAILED;
        }
    }
    return ErrorCode::SUCCESS;
}

ErrorCode Agent::AddWorkflows(const std::vector<std::string>& workflowNames)
{
    std::string error;
    openjiuwen_react_agent* agent = agentController_->EnsureAgent(&error);
    if (agent == nullptr) {
        return ErrorCode::EXECUTE_TASK_FAILED;
    }
    for (const std::string& name : workflowNames) {
        if (name.empty()) {
            return ErrorCode::WORKFLOW_NAME_IS_EMPTY;
        }
        if (!shim::EnsureWorkflowToolRegistered(name)) {
            return ErrorCode::GET_WORKFLOW_INFO_FAILED;
        }
        shim::ErrorSlot err;
        if (openjiuwen_react_agent_add_registered_tool(agent, shim::Sv(name), err.ptr()) !=
            OPENJIUWEN_STATUS_OK) {
            return ErrorCode::GET_WORKFLOW_INFO_FAILED;
        }
    }
    return ErrorCode::SUCCESS;
}

ErrorCode Agent::AddAgents(const std::vector<std::string>& agentNames)
{
    if (agentNames.empty()) {
        return ErrorCode::AGENT_NAME_IS_EMPTY;
    }
    // 原版语义（AgentController::AddAgents）：逐名查注册表（查不到即
    // GET_AGENT_INFO_FAILED），再挂载。这里查 shim 的 AgentCreators 校验
    // 后，把 RegisterAgent 注册的“委派工具”（名字 = 智能体名）挂到本
    // agent —— 模型把它当工具调用，执行时回到宿主 creator 建子 Agent。
    for (const std::string& name : agentNames) {
        if (name.empty()) {
            return ErrorCode::AGENT_NAME_IS_EMPTY;
        }
        std::lock_guard<std::mutex> lock(shim::ShimMutex());
        if (shim::AgentCreators().find(name) == shim::AgentCreators().end()) {
            shim::DeviceLog(6, "[jiuwen-shim] AddAgents: agent '" + name + "' is not registered");
            return ErrorCode::GET_AGENT_INFO_FAILED;
        }
    }
    std::string error;
    openjiuwen_react_agent* agent = agentController_->EnsureAgent(&error);
    if (agent == nullptr) {
        return ErrorCode::GET_AGENT_INFO_FAILED;
    }
    for (const std::string& name : agentNames) {
        shim::ErrorSlot err;
        if (openjiuwen_react_agent_add_registered_tool(agent, shim::Sv(name), err.ptr())
            != OPENJIUWEN_STATUS_OK) {
            shim::DeviceLog(6, "[jiuwen-shim] AddAgents: attach '" + name + "' failed: " + err.Message());
            return ErrorCode::GET_AGENT_INFO_FAILED;
        }
    }
    return ErrorCode::SUCCESS;
}

ErrorCode Agent::SubmitUserInputResponse(const std::string& requestId, UserResponseType responseType,
                                         const std::string& userInput)
{
    if (requestId.empty()) {
        return ErrorCode::INVALID_PARAM;
    }
    PendingInteraction pending;
    bool found = false;
    {
        std::lock_guard<std::mutex> lock(PendingInteractionMutex());
        const auto it = PendingInteractions().find(requestId);
        if (it != PendingInteractions().end()) {
            pending = it->second;
            found = true;
        }
    }
    if (!found) {
        shim::DeviceLog(6, "[jiuwen-shim] SubmitUserInputResponse: unknown requestId " + requestId);
        return ErrorCode::REQUEST_IS_NULL;
    }

    nlohmann::json response = nlohmann::json::object();
    response["request_id"] = requestId;
    response["responseType"] = static_cast<int>(responseType);
    response["userInput"] = userInput;
    if (responseType == UserResponseType::ERROR) {
        response["errorMessage"] = userInput;
    }

    shim::ErrorSlot err;
    if (openjiuwen_interaction_submit(shim::Sv(requestId), shim::Sv(pending.sessionId),
                                     shim::Jv(response.dump()), err.ptr()) != OPENJIUWEN_STATUS_OK) {
        shim::DeviceLog(6, "[jiuwen-shim] SubmitUserInputResponse failed: " + err.Message());
        return ErrorCode::EXECUTE_TASK_FAILED;
    }
    {
        std::lock_guard<std::mutex> lock(PendingInteractionMutex());
        PendingInteractions().erase(requestId);
    }
    return ErrorCode::SUCCESS;
}

ErrorCode Agent::DeleteMemory(const std::string& sessionId, MemoryType memoryType,
                              DeleteMemoryMode deleteMemoryMode) const
{
    if (sessionId.empty() || static_cast<int>(memoryType) > 1 ||
        static_cast<int>(deleteMemoryMode) > 3) return ErrorCode::INVALID_PARAM;
    if (memoryType == MemoryType::LONG_TERM) {
        return shim::DeletePersistentMemory(agentController_->config(), sessionId, deleteMemoryMode);
    }
    std::string error;
    auto* agent = agentController_->EnsureAgent(&error);
    if (!agent) return ErrorCode::DELETE_MEMORY_FAILED;
    shim::ErrorSlot err;
    if (openjiuwen_react_agent_clear_context(agent, shim::Sv(sessionId), err.ptr()) != OPENJIUWEN_STATUS_OK) {
        shim::DeviceLog(5, "[jiuwen-shim] clear context failed: " + err.Message());
        return ErrorCode::DELETE_MEMORY_FAILED;
    }
    return ErrorCode::SUCCESS;
}

} // namespace jiuwen
