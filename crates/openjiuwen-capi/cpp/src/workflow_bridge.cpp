/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Workflow 桥：jiuwen::Workflow 包装 capi workflow 句柄。
 * - AddComponent/AddConnect/AddConditionConnect 增量转发到 capi 构建器；
 * - WorkflowImpl 为 shim 内部类型（头文件只前置声明）；
 * - RunWorkflowShim：组 RunState（thread_local）→ openjiuwen_workflow_run。
 * 每次以 creator() 新建 Workflow 时使用唯一注册前缀，组件实例随图全新；
 * WorkflowImpl 析构时注销节点 trampoline——对齐旧 WorkflowFactory
 * “每次调用建新图”的语义，并避免并发调用互相覆盖。
 */
#include "shim_detail.h"

#include <atomic>

namespace jiuwen {

namespace {
std::atomic<uint64_t> g_workflowInstanceId{1};

std::string MakeWorkflowRegistryPrefix(const std::string& workflowId)
{
    return workflowId + "#" + std::to_string(g_workflowInstanceId.fetch_add(1));
}
} // namespace

// Workflow 类成员位于 jiuwen 命名空间，此处引入 shim 助手的短名。
using shim::ErrorSlot;
using shim::Jv;
using shim::OwnedJsonRef;
using shim::Sv;

// shim 内部实现：包装 capi workflow 句柄（头文件仅前置声明）。
class WorkflowImpl {
public:
    explicit WorkflowImpl(const WorkflowConfig& config)
        : config_(config), registryPrefix_(MakeWorkflowRegistryPrefix(config.id))
    {
        nlohmann::json card = nlohmann::json::object();
        card["id"] = config.id;
        card["name"] = config.name;
        card["version"] = config.version;
        card["description"] = config.description;
        nlohmann::json builder = nlohmann::json::object();
        builder["card"] = card;

        ErrorSlot err;
        if (openjiuwen_workflow_new(Jv(builder.dump()), &handle_, err.ptr()) != OPENJIUWEN_STATUS_OK) {
            handle_ = nullptr; // 建图失败：后续 AddComponent/AddConnect 一律返回 false
        }
    }

    explicit WorkflowImpl(const std::string& irJson)
        : config_(), registryPrefix_(MakeWorkflowRegistryPrefix("workflow"))
    {
        ErrorSlot err;
        if (openjiuwen_workflow_new(Jv(irJson), &handle_, err.ptr()) != OPENJIUWEN_STATUS_OK) {
            handle_ = nullptr;
            return;
        }
        // 从 builder JSON 的 card 恢复 WorkflowConfig（尽力而为）
        OwnedJsonRef out;
        if (openjiuwen_workflow_config(handle_, out.ptr(), err.ptr()) == OPENJIUWEN_STATUS_OK) {
            nlohmann::json parsed = out.Parse();
            if (parsed.is_object() && parsed.contains("card") && parsed["card"].is_object()) {
                const auto& card = parsed["card"];
                config_.id = card.value("id", "");
                config_.name = card.value("name", "");
                config_.version = card.value("version", "");
                config_.description = card.value("description", "");
            }
        }
    }

    ~WorkflowImpl()
    {
        for (const std::string& key : registeredComponentKeys_) {
            shim::UnregisterWorkflowNode(key);
        }
        if (handle_ != nullptr) {
            openjiuwen_workflow_free(handle_);
            handle_ = nullptr;
        }
    }

    openjiuwen_workflow* handle_{nullptr};
    WorkflowConfig config_;
    std::string registryPrefix_;
    std::vector<std::string> registeredComponentKeys_;
    std::vector<ComponentConfig> components_;

private:
    WorkflowImpl(const WorkflowImpl&) = delete;
    WorkflowImpl& operator=(const WorkflowImpl&) = delete;
};

Workflow::Workflow(const WorkflowConfig& config) : workflowConfig_(config)
{
    if (config.id.empty()) {
        return; // 与旧实现一致：无 id 不建图
    }
    workflowImpl_ = std::make_shared<WorkflowImpl>(config);
}

Workflow::Workflow(const std::string& IRJson)
{
    try {
        const nlohmann::json parsed = nlohmann::json::parse(IRJson);
        if (parsed.is_object() && parsed.contains("card") && parsed["card"].is_object()) {
            const auto& card = parsed["card"];
            workflowConfig_.id = card.value("id", "");
            workflowConfig_.name = card.value("name", "");
            workflowConfig_.version = card.value("version", "");
            workflowConfig_.description = card.value("description", "");
        }
    } catch (const std::exception&) {
        return;
    }
    if (workflowConfig_.id.empty()) {
        return;
    }
    workflowImpl_ = std::make_shared<WorkflowImpl>(IRJson);
}

bool Workflow::AddComponent(const ComponentConfig& config)
{
    if (workflowImpl_ == nullptr || workflowImpl_->handle_ == nullptr) {
        return false;
    }
    std::string error;
    if (!shim::RegisterWorkflowNode(workflowImpl_->handle_, workflowImpl_->registryPrefix_, config,
                                   &workflowImpl_->registeredComponentKeys_, &error)) return false;
    workflowImpl_->components_.push_back(config);
    return true;
}

bool Workflow::AddConnect(const std::string& srcCompId, const std::string& destCompId)
{
    if (workflowImpl_ == nullptr || workflowImpl_->handle_ == nullptr) {
        return false;
    }
    ErrorSlot err;
    return openjiuwen_workflow_add_connect(workflowImpl_->handle_, Sv(srcCompId), Sv(destCompId),
                                           err.ptr()) == OPENJIUWEN_STATUS_OK;
}

bool Workflow::AddConditionConnect(const std::string& switchCompId, const std::string& branchId,
                                   const std::string& destCompId)
{
    if (workflowImpl_ == nullptr || workflowImpl_->handle_ == nullptr) {
        return false;
    }
    ErrorSlot err;
    return openjiuwen_workflow_add_condition_connect(workflowImpl_->handle_, Sv(switchCompId), Sv(destCompId),
                                                     Sv(branchId), err.ptr()) == OPENJIUWEN_STATUS_OK;
}

bool Workflow::AddSubWorkflow(const std::string& workflowId)
{
    if (workflowImpl_ == nullptr || workflowId.empty()) {
        return false;
    }
    // 真实现：capi 引擎的子图由节点 type=workflow 运行期按 id 从 workflow
    // registry 解析，本调用的可落地语义 = 声明引用 + 确保目标可达（已注册
    // 则通过；本地有定义而未注册则兜底补注册；未知 id 显式失败）。
    return shim::EnsureSubWorkflowRegistered(workflowId);
}

std::shared_ptr<WorkflowImpl> Workflow::GetWorkflowImpl()
{
    return workflowImpl_;
}

const WorkflowConfig& Workflow::GetWorkflowConfig() const
{
    return workflowConfig_;
}

namespace shim {

namespace {
std::mutex executionMutex;
std::vector<std::weak_ptr<WorkflowExecution>> executions;
struct ExecutionRegistration {
    std::shared_ptr<WorkflowExecution> execution;
    explicit ExecutionRegistration(std::shared_ptr<WorkflowExecution> value) : execution(std::move(value))
    {
        if (execution) {
            std::lock_guard<std::mutex> lock(executionMutex);
            executions.push_back(execution);
        }
    }
    ~ExecutionRegistration()
    {
        if (!execution) return;
        ErasePendingInteractions(execution->pending);
        std::lock_guard<std::mutex> lock(executionMutex);
        executions.erase(std::remove_if(executions.begin(), executions.end(), [&](const auto& weak) {
            auto item = weak.lock();
            return !item || item == execution;
        }), executions.end());
    }
};
}

void WorkflowExecution::Cancel()
{
    if (cancelled.exchange(true)) return;
    std::vector<std::shared_ptr<Component>> components;
    std::vector<std::string> requests;
    {
        std::lock_guard<std::mutex> lock(mutex);
        components = active;
        requests = pending;
    }
    for (const auto& id : requests) {
        ErrorSlot error;
        openjiuwen_interaction_cancel(Sv(id), error.ptr());
    }
    for (const auto& component : components) {
        try { component->NotifyCancel(); } catch (...) { DeviceLog(5, "[jiuwen-shim] NotifyCancel threw"); }
    }
}

WorkflowExecution::~WorkflowExecution() { ErasePendingInteractions(pending); }

void WorkflowExecution::AddPending(const std::string& id)
{
    std::lock_guard<std::mutex> lock(mutex);
    pending.push_back(id);
    if (cancelled) {
        ErrorSlot error;
        openjiuwen_interaction_cancel(Sv(id), error.ptr());
    }
}

bool CancelWorkflow(const std::string& agentId, const std::string& sessionId, const std::string& requestId)
{
    std::vector<std::shared_ptr<WorkflowExecution>> targets;
    {
        std::lock_guard<std::mutex> lock(executionMutex);
        for (const auto& weak : executions) {
            auto run = weak.lock();
            if (run && run->agentId == agentId && run->sessionId == sessionId &&
                (requestId.empty() || run->requestId == requestId)) targets.push_back(std::move(run));
        }
    }
    for (const auto& run : targets) run->Cancel();
    return !targets.empty();
}

bool MatchesStreamFilter(const StreamFilter& filter, const StreamData& data)
{
    if (std::find(data.modes.begin(), data.modes.end(), filter.mode) == data.modes.end()) return false;
    for (const auto& entry : filter.filterMap) {
        auto it = data.headers.find(entry.first);
        if (it == data.headers.end() || std::find(entry.second.begin(), entry.second.end(), it->second) == entry.second.end())
            return false;
    }
    return true;
}

WorkflowRunResult RunWorkflowShim(const std::shared_ptr<Workflow>& workflow, const nlohmann::json& userInputs,
                                  const std::string& agentId, const std::string& agentName,
                                  const std::string& sessionId,
                                  const std::function<void(const std::shared_ptr<StreamData>&)>& streamEmitter,
                                  const std::weak_ptr<AgentController>& controller,
                                  const std::shared_ptr<WorkflowExecution>& execution, size_t depth,
                                  const std::shared_ptr<RuntimeContext>& parentContext)
{
    WorkflowRunResult result;
    if (depth >= 32) { result.error = "sub-workflow nesting exceeds 32"; return result; }
    if (workflow == nullptr) {
        result.error = "shim: workflow is null";
        return result;
    }
    const std::shared_ptr<WorkflowImpl> impl = workflow->GetWorkflowImpl();
    if (impl == nullptr || impl->handle_ == nullptr) {
        result.error = "shim: workflow impl is not built";
        return result;
    }

    RunState state;
    state.execution = execution ? execution : std::make_shared<WorkflowExecution>();
    auto run = state.execution;
    if (!execution) { run->agentId = agentId; run->sessionId = sessionId; }
    ExecutionRegistration registration(depth == 0 ? run : nullptr);
    if (run->cancelled) { result.cancelled = true; result.error = "workflow cancelled"; return result; }
    state.depth = depth;
    state.userInputs = userInputs;
    state.context = parentContext ? std::make_shared<RuntimeContext>(*parentContext) : std::make_shared<RuntimeContext>();
    state.context->context.erase("_shim_stream_scope");
    state.context->workflowConfig = workflow->GetWorkflowConfig();
    state.context->agentId = agentId;
    state.context->agentName = agentName;
    state.context->sessionId = sessionId;
    state.context->agentVersion = run->agentVersion;
    if (!PrepareRunComponents(impl->components_, state, result.error)) return result;
    auto components = state.components;
    auto context = state.context;
    std::vector<std::pair<std::weak_ptr<Component>, StreamFilter>> subscribers;
    for (const auto& entry : components) {
        StreamFilter filter{};
        if (entry.second->GetStreamFilter(filter)) subscribers.emplace_back(entry.second, std::move(filter));
    }

    RunStateGuard guard(std::move(state));

    // 组件流/交互作用域：StreamOutput / WaitForUserInput 在节点 Run 的同线程
    // 读到它，把数据/事件投给消费方的流回调（未传回调时两方法显式降级）。
    // controller：拥有本次运行的 Agent，组件交互据此登记
    // PendingInteractions 供 SubmitUserInputResponse 路由（check.md P2c）。
    ComponentStreamScope streamScope;
    streamScope.sessionId = sessionId;
    streamScope.agentId = agentId;
    streamScope.emitter = [streamEmitter, subscribers, weakContext = std::weak_ptr<RuntimeContext>(context)](const auto& data) {
        // Synchronous delivery preserves order. Exclude reentrant consumers
        // when ProcessStreamInput itself emits another chunk.
        static thread_local std::unordered_set<const Component*> delivering;
        auto current = weakContext.lock();
        if (!current || !data) return;
        for (const auto& subscriber : subscribers) {
            auto owner = subscriber.first.lock();
            if (!owner) continue;
            auto* component = owner.get();
            auto source = data->headers.find("componentId");
            if (source != data->headers.end() && source->second == component->GetConfig().id) continue;
            if (!MatchesStreamFilter(subscriber.second, *data) || !delivering.insert(component).second) continue;
            try { component->ProcessStreamInput(data, current); }
            catch (...) { delivering.erase(component); throw; }
            delivering.erase(component);
        }
        if (streamEmitter) streamEmitter(data);
    };
    streamScope.controller = controller;
    streamScope.execution = run;
    context->context["_shim_stream_scope"] = AnyValue(std::make_shared<std::any>(
        std::make_shared<ComponentStreamScope>(streamScope)));
    ComponentStreamGuard streamGuard(std::move(streamScope));

    OwnedJsonRef out;
    ErrorSlot err;
    openjiuwen_workflow_run_callbacks callbacks{};
    callbacks.struct_size = sizeof(callbacks);
    callbacks.userdata = run.get();
    callbacks.on_event = [](void* userdata, openjiuwen_json_view) -> openjiuwen_status {
        return static_cast<WorkflowExecution*>(userdata)->cancelled
            ? OPENJIUWEN_STATUS_CANCELLED : OPENJIUWEN_STATUS_OK;
    };
    const openjiuwen_status status = openjiuwen_workflow_run_stream(
        impl->handle_, EnsureRuntime(), Jv(userInputs.dump()), &callbacks, out.ptr(), err.ptr());
    if (run->cancelled) { result.cancelled = true; result.error = "workflow cancelled"; return result; }
    if (status != OPENJIUWEN_STATUS_OK) {
        result.error = err.Message().empty() ? ("shim: workflow run failed with status " +
                                                std::to_string(static_cast<int>(status)))
                                             : err.Message();
        return result;
    }
    const nlohmann::json envelope = out.Parse();
    if (envelope.is_object()) {
        result.ok = true;
        result.output = envelope.value("output", nlohmann::json());
        result.outputNode = envelope.value("output_node", "");
    } else {
        result.ok = true;
        result.output = nlohmann::json();
    }
    return result;
}

bool GetWorkflowBuilderJson(const std::shared_ptr<Workflow>& workflow, std::string* builderJson)
{
    if (workflow == nullptr || builderJson == nullptr) {
        return false;
    }
    const std::shared_ptr<WorkflowImpl> impl = workflow->GetWorkflowImpl();
    if (impl == nullptr || impl->handle_ == nullptr) {
        return false;
    }
    OwnedJsonRef out;
    ErrorSlot err;
    if (openjiuwen_workflow_config(impl->handle_, out.ptr(), err.ptr()) != OPENJIUWEN_STATUS_OK) {
        return false;
    }
    if (out.Empty()) {
        return false;
    }
    *builderJson = out.Str();
    return true;
}

bool EnsureSubWorkflowRegistered(const std::string& workflowId)
{
    if (workflowId.empty()) {
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(ShimMutex());
        if (WorkflowInstances().count(workflowId) > 0) {
            // RegisterWorkflow 已同步登记到 capi workflow registry，引用可达。
            return true;
        }
    }
    // 兜底：本地有定义而实例未登记（防御消费方绕过 RegisterWorkflow 的场
    // 景）——补走一遍注册路径（幂等：capi register_workflow 同 id 覆盖）。
    ToolInfo info;
    std::function<std::shared_ptr<Workflow>()> creator;
    {
        std::lock_guard<std::mutex> lock(ShimMutex());
        const auto it = WorkflowCreators().find(workflowId);
        if (it != WorkflowCreators().end()) {
            info = it->second.info;
            creator = it->second.creator;
        }
    }
    if (!creator) {
        DeviceLog(6, "[jiuwen-shim] AddSubWorkflow('" + workflowId
                         + "'): unknown sub-workflow (RegisterWorkflow it first)");
        return false;
    }
    return jiuwen::ResourceManager::GetInstance().RegisterWorkflow(info, creator) == ErrorCode::SUCCESS;
}

} // namespace shim
} // namespace jiuwen
