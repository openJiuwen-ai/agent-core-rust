/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Agent 桥：jiuwen::Agent → capi react agent。
 * - AgentController（shim 内部类，头文件仅前置声明）持有配置与懒建的
 *   capi agent 句柄；
 * - Invoke：Request → inputs JSON → openjiuwen_react_agent_invoke（阻塞），
 *   成功后以单条 MESSAGE_END StreamData 回调（骨架折衷：不做逐 chunk 流，
 *   见 README“已知折衷”）；
 * - InvokeWorkflow：查 WorkflowCreators → 每次建新图 → RunWorkflowShim；
 * - AddTools/AddWorkflows：capi 侧按名挂载已注册工具（workflow 以工具形态）；
 * - AddAgents/SubmitUserInputResponse/DeleteMemory：骨架存根（README 桩清单）。
 */
#include "shim_detail.h"

#include <cstdio>

namespace jiuwen {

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
        configure["model_provider"] = "openai";
        configure["max_iterations"] = config_->maxTurn;
        // ensure_llm 建客户端必需（缺失即真机报错的那一项）。
        if (!apiBase.empty() || !apiKey.empty()) {
            configure["model_client_config"] = nlohmann::json{
                {"client_id", config_->id},
                {"client_provider", "openai"},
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
        if (!modelObj.empty()) {
            configure["model_config_obj"] = modelObj;
        }
        if (openjiuwen_react_agent_configure(agent_, shim::Jv(configure.dump()), err.ptr()) !=
            OPENJIUWEN_STATUS_OK) {
            shim::DeviceLog(5, "[jiuwen-shim] react agent configure failed: " + err.Message());
        }
        // prompt hook：创建时快照注册（tvservice 先 RegisterPromptHook 再建 Agent，
        // 顺序满足；之后新增的 hook 只影响之后创建的 Agent，README 已注明）。
        for (const std::shared_ptr<PromptHook>& hook : shim::SnapshotPromptHooks()) {
            if (hook == nullptr) {
                continue;
            }
            openjiuwen_prompt_hook_callbacks callbacks{};
            callbacks.struct_size = sizeof(callbacks);
            callbacks.userdata = new HookTrampolineData{hook};
            callbacks.before_model_call = &HookBeforeModelCall;
            callbacks.destroy = &DestroyHookTrampoline;
            openjiuwen_prompt_hook* handle = nullptr;
            if (openjiuwen_prompt_hook_register(agent_, &callbacks, &handle, err.ptr()) ==
                OPENJIUWEN_STATUS_OK) {
                hooks_.push_back(handle);
            } else {
                delete static_cast<HookTrampolineData*>(callbacks.userdata);
            }
        }
        return agent_;
    }

private:
    AgentController(const AgentController&) = delete;
    AgentController& operator=(const AgentController&) = delete;

    // hook trampoline：before_model_call 时把 hook 返回的消息追加到 messages 末尾。
    struct HookTrampolineData {
        std::shared_ptr<PromptHook> hook;
    };

    static openjiuwen_status HookBeforeModelCall(void* userdata, openjiuwen_json_view inputs,
                                                 openjiuwen_owned_json* output, openjiuwen_error* error)
    {
        auto* self = static_cast<HookTrampolineData*>(userdata);
        try {
            nlohmann::json modelInputs = nlohmann::json::parse(shim::ToString(inputs));
            if (!modelInputs.is_object() || !modelInputs.contains("messages") ||
                !modelInputs["messages"].is_array()) {
                return OPENJIUWEN_STATUS_OK; // 无 messages 可改：不修改（output 留空）
            }
            const std::string requestId = modelInputs.value("request_id", std::string());
            const LlmMessageList extra = self->hook->BuildExtraMessages(requestId);
            if (extra.empty()) {
                return OPENJIUWEN_STATUS_OK;
            }
            for (const std::shared_ptr<BaseMessage>& message : extra) {
                if (message == nullptr) {
                    continue;
                }
                nlohmann::json encoded = nlohmann::json::object();
                encoded["role"] = message->role;
                encoded["content"] = message->content;
                modelInputs["messages"].push_back(encoded);
            }
            return shim::WriteJson(modelInputs.dump(), output, error);
        } catch (const std::exception&) {
            // hook 永不破坏主循环（对齐 capi 注释：失败按“未修改”继续）。
            return OPENJIUWEN_STATUS_OK;
        }
    }

    static void DestroyHookTrampoline(void* userdata)
    {
        delete static_cast<HookTrampolineData*>(userdata);
    }

    std::shared_ptr<AgentConfig> config_;
    mutable std::mutex mutex_;
    openjiuwen_react_agent* agent_{nullptr};
    std::vector<openjiuwen_prompt_hook*> hooks_;
};

Agent::Agent(const std::shared_ptr<AgentConfig>& config)
{
    agentController_ = std::make_shared<AgentController>(config);
}

Response Agent::Invoke(const std::shared_ptr<Request>& message, const StreamFilter& filter,
                       const std::function<void(const std::shared_ptr<StreamData>&)>& callback) const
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
    // Request → inputs JSON
    nlohmann::json inputs = nlohmann::json::object();
    inputs["query"] = message->query;
    inputs["request_id"] = message->requestId;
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

    shim::OwnedJsonRef out;
    shim::ErrorSlot err;
    const openjiuwen_status status =
        openjiuwen_react_agent_invoke(agent, shim::Jv(inputs.dump()), &options, out.ptr(), err.ptr());
    if (status != OPENJIUWEN_STATUS_OK) {
        response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
        response.message = err.Message().empty() ? ("react agent invoke failed with status " +
                                                     std::to_string(static_cast<int>(status)))
                                                 : err.Message();
        return response;
    }
    if (callback) {
        auto data = std::make_shared<StreamData>();
        data->modes = {filter.mode};
        data->code = static_cast<int>(StreamCode::MESSAGE_END);
        data->payload = out.Str();
        callback(data);
    }
    response.errorCode = ErrorCode::SUCCESS;
    response.status = TaskStatus::SUCCESS;
    response.message = out.Str();
    return response;
}

Response Agent::InvokeWorkflow(const std::shared_ptr<WorkflowRequest>& request, const StreamFilter& filter,
                               const std::function<void(const std::shared_ptr<StreamData>&)>& callback) const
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
    // 4) 执行（RunState 由 RunWorkflowShim 压栈，组件绑定在其上解析）
    const AgentConfig& agentConfig = agentController_->config();
    const shim::WorkflowRunResult run = shim::RunWorkflowShim(workflow, userInputs, agentConfig.id,
                                                              agentConfig.name, request->sessionId);
    // 5) 回调 + Response
    if (callback) {
        auto data = std::make_shared<StreamData>();
        data->modes = {filter.mode};
        data->code = static_cast<int>(StreamCode::MESSAGE_END);
        data->payload = run.ok ? run.output.dump() : run.error;
        callback(data);
    }
    if (run.ok) {
        response.errorCode = ErrorCode::SUCCESS;
        response.status = TaskStatus::SUCCESS;
        response.message = run.output.dump();
    } else {
        response.errorCode = ErrorCode::EXECUTE_TASK_FAILED;
        response.message = run.error;
    }
    return response;
}

Response Agent::Cancel(const std::string& sessionId, const std::string& requestId) const
{
    Response response;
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
    return response;
}

ErrorCode Agent::AddTools(const std::vector<std::string>& toolNames)
{
    std::string error;
    openjiuwen_react_agent* agent = agentController_->EnsureAgent(&error);
    if (agent == nullptr) {
        return ErrorCode::EXECUTE_TASK_FAILED;
    }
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
    (void)agentNames;
    // 骨架存根：capi 未提供 agent 注册表（ResourceMgr 不收 agent），
    // 子 agent 挂载暂不生效（README 桩清单）。
    return ErrorCode::SUCCESS;
}

ErrorCode Agent::SubmitUserInputResponse(const std::string& requestId, UserResponseType responseType,
                                         const std::string& userInput)
{
    (void)requestId;
    (void)responseType;
    (void)userInput;
    // 骨架存根：WaitForUserInput 为桩，无在途等待请求可应答（README 桩清单）。
    return ErrorCode::SUCCESS;
}

ErrorCode Agent::DeleteMemory(const std::string& sessionId, MemoryType memoryType,
                              DeleteMemoryMode deleteMemoryMode) const
{
    (void)sessionId;
    (void)memoryType;
    (void)deleteMemoryMode;
    // 骨架存根：记忆删除接口未下沉（README 桩清单）。返回 SUCCESS 以免
    // tvservice 的会话清理路径被错误码打断。
    return ErrorCode::SUCCESS;
}

} // namespace jiuwen
