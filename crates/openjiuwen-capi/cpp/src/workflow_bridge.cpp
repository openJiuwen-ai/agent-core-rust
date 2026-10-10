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
    return shim::RegisterWorkflowNode(workflowImpl_->handle_, workflowImpl_->registryPrefix_, config,
                                      &workflowImpl_->registeredComponentKeys_, &error);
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
    (void)workflowId;
    // 骨架：登记语义。capi 引擎的子图能力由节点 type=workflow + 已注册 workflow
    // 承载（RegisterWorkflow 会同步登记到 capi workflow registry），本调用点
    // 无需额外动作（tvservice 当前未调用）。
    return true;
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

WorkflowRunResult RunWorkflowShim(const std::shared_ptr<Workflow>& workflow, const nlohmann::json& userInputs,
                                  const std::string& agentId, const std::string& agentName,
                                  const std::string& sessionId)
{
    WorkflowRunResult result;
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
    state.userInputs = userInputs;
    state.context = std::make_shared<RuntimeContext>();
    state.context->workflowConfig = workflow->GetWorkflowConfig();
    state.context->agentId = agentId;
    state.context->agentName = agentName;
    state.context->sessionId = sessionId;

    RunStateGuard guard(std::move(state));

    OwnedJsonRef out;
    ErrorSlot err;
    const openjiuwen_status status =
        openjiuwen_workflow_run(impl->handle_, EnsureRuntime(), Jv(userInputs.dump()), out.ptr(), err.ptr());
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

} // namespace shim
} // namespace jiuwen
