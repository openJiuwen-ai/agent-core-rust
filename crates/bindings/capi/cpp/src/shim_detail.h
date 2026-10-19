/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * jiuwen-core shim（路线 B'）内部共享声明。
 *
 * 对外编译面（include/）是随仓库提供的 jiuwen-lite 头文件快照和 nlohmann/json。
 * 本头仅被 src 下各 .cpp 使用，不随 include/ 一起交付，不属于稳定 ABI。
 */
#ifndef JIUWEN_SHIM_DETAIL_H
#define JIUWEN_SHIM_DETAIL_H

#include "platform.h"
#include "Agent.h"
#include "AgentStruct.h"
#include "AnyValue.h"
#include "ArktsWrapper.h"
#include "BaseDB.h"
#include "BaseModel.h"
#include "Component.h"
#include "ErrorCode.h"
#include "ResourceManager.h"
#include "Tool.h"
#include "Workflow.h"
#include "PromptHook.h"
#include "common/trace/BaseTrace.h"
#include "common/trace/SpanView.h"
#include "common/trace/TaskTraceManager.h"
#include "common/trace/TraceType.h"
#include "llm/Message.h"

#include <nlohmann/json.hpp>
#include "openjiuwen/openjiuwen.h"

#include <cstdint>
#include <atomic>
#include <condition_variable>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

// Windows SDK headers used by the host toolchain define short, generic
// macros that collide with the legacy jiuwen enum members (ERROR/SUCCESS).
// Keep the public jiuwen-lite headers unchanged and contain the cleanup here.
#if defined(_WIN32)
#  ifdef ERROR
#    undef ERROR
#  endif
#  ifdef SUCCESS
#    undef SUCCESS
#  endif
#endif

namespace jiuwen {
namespace shim {

// ===== capi 视图 / RAII 助手 =====
// 注意：C 回调写 `openjiuwen_owned_json*` 输出必须走
// `openjiuwen_owned_json_clone`（库自己的分配器），直接 malloc 会在释放时
// 撞上 Rust 分配器。`openjiuwen_error_set_message` 同理。

inline openjiuwen_string_view Sv(const std::string& s)
{
    return openjiuwen_string_view{reinterpret_cast<const uint8_t*>(s.data()), s.size()};
}

inline openjiuwen_json_view Jv(const std::string& s)
{
    return openjiuwen_json_view{reinterpret_cast<const uint8_t*>(s.data()), s.size()};
}

inline std::string ToString(openjiuwen_string_view v)
{
    return std::string(reinterpret_cast<const char*>(v.data), v.size);
}

inline std::string ToString(openjiuwen_json_view v)
{
    return std::string(reinterpret_cast<const char*>(v.data), v.size);
}

// 把 JSON 文本写入 C 回调的 owned_json 输出（官方通道：owned_json_clone）。
inline openjiuwen_status WriteJson(const std::string& json, openjiuwen_owned_json* output,
                                   openjiuwen_error* error)
{
    return openjiuwen_owned_json_clone(Jv(json), output, error);
}

inline void SetError(openjiuwen_error* error, int32_t code, const std::string& message)
{
    if (error != nullptr) {
        openjiuwen_error_set_message(error, code, Sv(message));
    }
}

// 设备诊断日志：优先 hilog（运行期 dlopen libhilog.so，tag=Jiuwen-Shim），
// 宿主机/无 hilog 环境回退 stderr。level 对齐 HiLog：3=DEBUG 4=INFO 5=WARN 6=ERROR。
void DeviceLog(int level, const std::string& message);

// 读侧 owned_json RAII（只读 capi 返回的 JSON）。
class OwnedJsonRef {
public:
    OwnedJsonRef() = default;
    ~OwnedJsonRef() { openjiuwen_owned_json_free(&value_); }
    openjiuwen_owned_json* ptr() { return &value_; }
    bool Empty() const { return value_.data == nullptr || value_.size == 0; }
    std::string Str() const
    {
        return Empty() ? std::string() : std::string(reinterpret_cast<const char*>(value_.data), value_.size);
    }
    nlohmann::json Parse() const
    {
        if (Empty()) {
            return nlohmann::json();
        }
        try {
            return nlohmann::json::parse(Str());
        } catch (const std::exception&) {
            return nlohmann::json();
        }
    }
private:
    OwnedJsonRef(const OwnedJsonRef&) = delete;
    OwnedJsonRef& operator=(const OwnedJsonRef&) = delete;
    openjiuwen_owned_json value_{};
};

// 读侧 error RAII。
class ErrorSlot {
public:
    ErrorSlot() = default;
    ~ErrorSlot() { openjiuwen_error_free(&value_); }
    openjiuwen_error* ptr() { return &value_; }
    bool Ok() const { return value_.code == 0; }
    int32_t Code() const { return value_.code; }
    std::string Message() const
    {
        return value_.message.data == nullptr
            ? std::string()
            : std::string(reinterpret_cast<const char*>(value_.message.data), value_.message.size);
    }
private:
    ErrorSlot(const ErrorSlot&) = delete;
    ErrorSlot& operator=(const ErrorSlot&) = delete;
    openjiuwen_error value_{};
};

// ===== 全局 runtime 与进程内注册表（registry.cpp） =====

openjiuwen_runtime* EnsureRuntime();

using ComponentCreatorFn = std::function<std::unique_ptr<Component>(const ComponentConfig&)>;
struct ComponentEntry {
    ComponentCreatorFn creator;
};
// key = 组件 type（旧 ComponentFactory 同款：忽略版本号）
std::unordered_map<std::string, ComponentEntry>& ComponentCreators();

struct ToolEntry {
    ToolInfo info;
    std::function<std::shared_ptr<Tool>()> creator;
};
// key = 工具名
std::unordered_map<std::string, ToolEntry>& ToolCreators();

struct WorkflowEntry {
    ToolInfo info;
    std::function<std::shared_ptr<Workflow>()> creator;
};
// key = 工作流名
std::unordered_map<std::string, WorkflowEntry>& WorkflowCreators();

struct AgentEntry {
    AgentCard card;
    std::function<std::shared_ptr<Agent>()> creator;
};
// key = 智能体名
std::unordered_map<std::string, AgentEntry>& AgentCreators();

std::mutex& ShimMutex();

bool HasHostModelProvider(const std::string& name);
using DBCreator = std::function<std::shared_ptr<BaseDB>(const DBConfig&)>;
std::unordered_map<std::string, DBCreator>& DBCreators();
ErrorCode DeletePersistentMemory(const AgentConfig& config, const std::string& sessionId,
                                 DeleteMemoryMode mode);

// Shared cancellation state survives nested runs and in-flight callbacks.
struct WorkflowExecution {
    ~WorkflowExecution();
    std::atomic<bool> cancelled{false};
    std::mutex mutex;
    std::vector<std::shared_ptr<Component>> active;
    std::vector<std::string> pending;
    std::string agentId, sessionId, requestId, agentVersion;
    void Cancel();
    void AddPending(const std::string& id);
};
bool CancelWorkflow(const std::string& agentId, const std::string& sessionId,
                    const std::string& requestId);
bool MatchesStreamFilter(const StreamFilter& filter, const StreamData& data);

// ===== 工作流运行态（component_bridge.cpp） =====
// capi 引擎单线程顺序执行节点（worklist + block_on），同一 run 的全部组件
// trampoline 都在本线程被调，因此用 thread_local 栈承载“user 输入 + 各节点
// 输出”，供 ${user.inputs.*} / ${nodeId.field} 声明式绑定解析。子工作流
// 在独立线程创建上下文并执行，完成后 join；只共享取消状态和流回调。

struct RunState {
    std::unordered_map<std::string, std::shared_ptr<Component>> components;
    std::shared_ptr<WorkflowExecution> execution;
    size_t depth{0};
    nlohmann::json userInputs;                                   // ${user.inputs.*} 解析源
    std::unordered_map<std::string, nlohmann::json> nodeOutputs; // ${nodeId.field} 解析源
    std::shared_ptr<RuntimeContext> context;                     // 本轮 RuntimeContext
};

bool PrepareRunComponents(const std::vector<ComponentConfig>& configs, RunState& state, std::string& error);

RunState* CurrentRun();
void PushRunState(RunState* state);
void PopRunState();

class RunStateGuard {
public:
    explicit RunStateGuard(RunState state) : state_(std::move(state)) { PushRunState(&state_); }
    ~RunStateGuard() { PopRunState(); }
private:
    RunStateGuard(const RunStateGuard&) = delete;
    RunStateGuard& operator=(const RunStateGuard&) = delete;
    RunState state_;
};

// ===== 组件流/交互上下文（component_bridge.cpp） =====
// 同样是 workflow 执行线程的 thread_local 栈：持有消费方的流回调
// （InvokeWorkflow 的 stream callback）。组件基类方法（StreamOutput /
// WaitForUserInput）优先从 RuntimeContext 取得拥有所有权的流作用域，
// 支持宿主在 Run 内创建并 join 的工作线程。流先分发给组件订阅者，再到外部回调。

struct ComponentStreamScope {
    std::shared_ptr<WorkflowExecution> execution;
    std::string sessionId;
    std::string agentId;
    // 拥有本次 workflow 运行的 Agent（InvokeWorkflow 路径传入；工具形态 /
    // 独立运行时为空）。组件交互事件据此登记 PendingInteractions，供
    // SubmitUserInputResponse 路由回填（check.md P2c）。
    std::weak_ptr<AgentController> controller;
    std::function<void(const std::shared_ptr<StreamData>&)> emitter; // 可空
    // 本轮运行登记的待回填交互 id（InteractionEmitTrampoline 写入；
    // mutable：trampoline 持 const 指针）。作用域弹出时统一清理，
    // 语义对齐 agent 流的 PendingGuard。
    mutable std::vector<std::string> pendingInteractions;
};

const ComponentStreamScope* CurrentComponentStreamScope();
std::shared_ptr<ComponentStreamScope> ContextStreamScope(const std::shared_ptr<RuntimeContext>& context);
void PushComponentStreamScope(ComponentStreamScope scope);
void PopComponentStreamScope();

class ComponentStreamGuard {
public:
    explicit ComponentStreamGuard(ComponentStreamScope scope) : scope_(std::move(scope))
    {
        PushComponentStreamScope(scope_);
    }
    ~ComponentStreamGuard() { PopComponentStreamScope(); }
private:
    ComponentStreamGuard(const ComponentStreamGuard&) = delete;
    ComponentStreamGuard& operator=(const ComponentStreamGuard&) = delete;
    ComponentStreamScope scope_;
};

// ===== 待回填交互登记表（agent_bridge.cpp 实现） =====
// SubmitUserInputResponse 的路由依据：interactionId → (AgentController,
// sessionId)。Agent 流（Invoke 的 interaction chunk）与组件流
//（InteractionEmitTrampoline）都往这里登记。

void RegisterPendingInteraction(const std::string& interactionId,
                                const std::weak_ptr<AgentController>& controller,
                                const std::string& sessionId);
void ErasePendingInteractions(const std::vector<std::string>& interactionIds);

// ===== 子 Agent 委派登记表（agent_bridge.cpp 实现） =====
// AgentExecuteTrampoline（registry.cpp）运行期登记 {父会话 → (子 Agent,
// 子会话, 子请求)}；父 Agent::Cancel 据表把取消传递给仍在运行的子 Agent
//（check.md P6）。父会话为空（非会话态调用）时登记为空操作。

void RegisterAgentDelegation(const std::string& parentSessionId, const std::weak_ptr<Agent>& agent,
                             const std::string& subSessionId, const std::string& subRequestId);
void EraseAgentDelegation(const std::string& parentSessionId, const std::string& subSessionId);
void CancelSessionDelegations(const std::string& parentSessionId);

// capi interaction_wait 的 emit 回调：把 interaction 事件 JSON 包成
// StreamData 投给当前组件流作用域（PARTIAL_CONTENT）。
int32_t InteractionEmitTrampoline(void* userdata, openjiuwen_json_view event);

// ===== 编解码（component_bridge.cpp） =====

nlohmann::json AnyValueToJson(const AnyValue& value);
AnyValue JsonToAnyValue(const nlohmann::json& value);
std::string JsonToString(const nlohmann::json& value);
std::string AnyValueToString(const AnyValue& value);

// ===== 节点注册（component_bridge.cpp，workflow_bridge.cpp 调用） =====
// 把一个 ComponentConfig 挂到 capi workflow 上：
// - jiuwen.switchCase            → switch trampoline（分支表达式求值，输出 _branch）
// - jiuwen.workflowComposite     → type=workflow 子图节点（ref = reference.id，
//                                  check.md P8）
// - 其余类型                      → 业务组件 trampoline（懒建实例 + 声明式绑定 + Run）
// 注册键 = "<workflow-instance-prefix>/<nodeId>"，节点 ref 指向该键，避免
// 并发创建同名 workflow 时互相覆盖；nodeId 保持业务语义。
bool RegisterWorkflowNode(openjiuwen_workflow* workflow, const std::string& workflowId,
                          const ComponentConfig& config, std::vector<std::string>* registeredKeys,
                          std::string* error);
bool UnregisterWorkflowNode(const std::string& registryKey);

// ===== 工作流执行（workflow_bridge.cpp） =====

struct WorkflowRunResult {
    bool ok{false};
    bool cancelled{false};
    nlohmann::json output;
    std::string outputNode;
    std::string error;
};

WorkflowRunResult RunWorkflowShim(const std::shared_ptr<Workflow>& workflow,
                                  const nlohmann::json& userInputs,
                                  const std::string& agentId, const std::string& agentName,
                                  const std::string& sessionId,
                                  const std::function<void(const std::shared_ptr<StreamData>&)>&
                                      streamEmitter = {},
                                  const std::weak_ptr<AgentController>& controller = {},
                                  const std::shared_ptr<WorkflowExecution>& execution = {},
                                  size_t depth = 0,
                                  const std::shared_ptr<RuntimeContext>& parentContext = {});

// AddSubWorkflow 的可达性保障：确认 workflowId 已登记到 capi workflow
// registry（节点 type=workflow 运行期按 id 解析）。本地有 creator 而实例
// 未登记时兜底补注册；完全未知返回 false。
bool EnsureSubWorkflowRegistered(const std::string& workflowId);

// ===== prompt hook 快照（prompt_hook_bridge.cpp） =====

std::vector<std::shared_ptr<PromptHook>> SnapshotPromptHooks();

// Keeps the template workflow used by the capi sub-workflow registry alive so
// its component trampolines remain registered for nested workflow calls.
std::unordered_map<std::string, std::shared_ptr<Workflow>>& WorkflowInstances();

// ===== 工具/工作流 → capi tool card（registry.cpp） =====

nlohmann::json ToolInfoInputParams(const ToolInfo& info);

// ===== LLM token 用量账本（trace_bridge.cpp） =====
// Rust 内核把每次 LLM 调用的用量以 llm_usage chunk 透传到流事件面（每次
// 调用一个 chunk：input_tokens / output_tokens）。agent_bridge.cpp 在流循环
// 里 RecordLlmUsage（键 = requestId = task_id），SummarizeTask 末尾读取快照
// 填充 TaskSummary 的 5 个 token 字段，ClearTask 时清账。

struct LlmUsageStats {
    int64_t promptTokens = 0;
    int64_t completionTokens = 0;
    int64_t promptTokensMax = 0;
    int64_t completionTokensMax = 0;
    int64_t TotalTokens() const { return promptTokens + completionTokens; }
};

void RecordLlmUsage(const std::string& taskId, int64_t promptTokens, int64_t completionTokens);
// 读取快照，不清账（SummarizeTask 可重复调用；ClearTask 负责清理）。
LlmUsageStats TakeLlmUsage(const std::string& taskId);
void ClearLlmUsage(const std::string& taskId);

// 工具/工作流 trampoline 的共享 userdata（registry.cpp 拥有实现）。
struct ToolTrampolineData {
    ToolTrampolineData();
    std::mutex mutex;
    std::string name;
    std::shared_ptr<Tool> tool; // 工具形态：首次调用创建并复用；工作流形态：不使用
};

openjiuwen_status ToolInvokeTrampoline(void* userdata, openjiuwen_json_view inputs,
                                       openjiuwen_owned_json* output, openjiuwen_error* error);
void DestroyToolTrampoline(void* userdata);
openjiuwen_status WorkflowToolInvokeTrampoline(void* userdata, openjiuwen_json_view inputs,
                                               openjiuwen_owned_json* output, openjiuwen_error* error);

// 注册 capi tool card（工具与工作流共用）。
bool RegisterCapiTool(const ToolInfo& info, void* userdata, openjiuwen_tool_invoke_fn invoke,
                      openjiuwen_userdata_destroy_fn destroy);

// 确保 workflow 已以“工具”形态注册进 capi（幂等）。
bool EnsureWorkflowToolRegistered(const std::string& name);

// 取 workflow 的 builder JSON（openjiuwen_workflow_config 的包装，workflow_bridge.cpp）。
bool GetWorkflowBuilderJson(const std::shared_ptr<Workflow>& workflow, std::string* builderJson);

// ===== 宿主模型 / 意图 / 子智能体回调（registry.cpp） =====
// openjiuwen_json_call_fn 的三个实现：Rust 内核（HostModelClient /
// IntentTool / AgentDelegateTool）经 spawn_blocking 回到 C++ 宿主。
// 返回 view 的契约：Rust 端在调用返回前立即拷贝，因此用 thread_local
// buffer 承载（JsonCallReply）；空 view（data=null/size=0）= 失败信号。

// RegisterModel 的回调 userdata：模型名 + creator（进程生命周期持有，
// 注册表无注销路径，不随注册调用释放）。
struct ModelTrampolineData {
    std::string name;
    std::function<std::unique_ptr<BaseModel>(const ModelConfig&)> creator;
};

// RegisterAgent 的回调 userdata：智能体名 + creator。
struct AgentTrampolineData {
    std::string name;
    std::function<std::shared_ptr<Agent>()> creator;
};

// 把回复文本存进 thread_local buffer 并返回其 view（调用方需保证 text
// 非空——空 view 是失败信号）。
openjiuwen_string_view JsonCallReply(const std::string& text);

// request {"model","apiKey","baseUrl","messages","tools"?} → 构造 ModelConfig
// → creator 建宿主 BaseModel → content["messages"](+content["tools"]) →
// Invoke → AIMessage 转 AssistantMessage JSON（对齐原版 LLMComponent wire）。
openjiuwen_string_view ModelInvokeTrampoline(void* userdata, openjiuwen_json_view request);

// 流式变体（check.md P5）：同 ModelInvokeTrampoline 的 wire，但把 emit 回调
// 包装成 BaseModel::Invoke 的流回调（content, index, StreamCode）——宿主在
// Invoke 内同步吐增量，逐个透传给 Rust 侧；返回值仍是最终完整消息 JSON
// （tool calls / usage 落在收尾 chunk 上，不重复已流出文本）。
openjiuwen_string_view ModelStreamTrampoline(void* userdata, openjiuwen_json_view request,
                                             openjiuwen_stream_emit_fn emit, void* emit_userdata);

// payload {"intentName","intentParam",...} → ArktsWrapper::invoke
// ("intentExecute", ...)；非 OHOS 构建返回 "only support OHOS ArkTs"
// （原版 IntentCustomClient 同款文本结果）。
openjiuwen_string_view IntentExecuteTrampoline(void* userdata, openjiuwen_json_view request);

// inputs（模型调用委派工具的参数）→ creator 建子 Agent → 独立会话同步
// Invoke（流事件经 capi tool emit 转发到父会话，父取消经委派登记表传递，
// check.md P6）→ Response JSON {"errorCode","status","message"}。
openjiuwen_string_view AgentExecuteTrampoline(void* userdata, openjiuwen_json_view request);

} // namespace shim
} // namespace jiuwen

#endif // JIUWEN_SHIM_DETAIL_H
