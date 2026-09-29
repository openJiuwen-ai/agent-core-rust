/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * jiuwen-core shim（路线 B'）内部共享声明。
 *
 * 对外编译面（include/）= jiuwen-lite 15 头（原样）+ PromptHook.h + llm/Message.h。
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
#include "common/hook/PromptHook.h"
#include "common/trace/BaseTrace.h"
#include "common/trace/SpanView.h"
#include "common/trace/TaskTraceManager.h"
#include "common/trace/TraceType.h"
#include "llm/Message.h"

#include <nlohmann/json.hpp>
#include "openjiuwen/openjiuwen.h"

#include <cstdint>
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

// ===== 工作流运行态（component_bridge.cpp） =====
// capi 引擎单线程顺序执行节点（worklist + block_on），同一 run 的全部组件
// trampoline 都在本线程被调，因此用 thread_local 栈承载“user 输入 + 各节点
// 输出”，供 ${user.inputs.*} / ${nodeId.field} 声明式绑定解析。子工作流
// 递归 run 同线程，压栈/弹栈自然嵌套。

struct RunState {
    nlohmann::json userInputs;                                   // ${user.inputs.*} 解析源
    std::unordered_map<std::string, nlohmann::json> nodeOutputs; // ${nodeId.field} 解析源
    std::shared_ptr<RuntimeContext> context;                     // 本轮 RuntimeContext
};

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

// ===== 编解码（component_bridge.cpp） =====

nlohmann::json AnyValueToJson(const AnyValue& value);
AnyValue JsonToAnyValue(const nlohmann::json& value);
std::string JsonToString(const nlohmann::json& value);
std::string AnyValueToString(const AnyValue& value);

// ===== 节点注册（component_bridge.cpp，workflow_bridge.cpp 调用） =====
// 把一个 ComponentConfig 挂到 capi workflow 上：
// - jiuwen.switchCase → switch trampoline（分支表达式求值，输出 _branch）
// - 其余类型         → 业务组件 trampoline（懒建实例 + 声明式绑定 + Run）
// 注册键 = "<workflow-instance-prefix>/<nodeId>"，节点 ref 指向该键，避免
// 并发创建同名 workflow 时互相覆盖；nodeId 保持业务语义。
bool RegisterWorkflowNode(openjiuwen_workflow* workflow, const std::string& workflowId,
                          const ComponentConfig& config, std::vector<std::string>* registeredKeys,
                          std::string* error);
bool UnregisterWorkflowNode(const std::string& registryKey);

// ===== 工作流执行（workflow_bridge.cpp） =====

struct WorkflowRunResult {
    bool ok{false};
    nlohmann::json output;
    std::string outputNode;
    std::string error;
};

WorkflowRunResult RunWorkflowShim(const std::shared_ptr<Workflow>& workflow,
                                  const nlohmann::json& userInputs,
                                  const std::string& agentId, const std::string& agentName,
                                  const std::string& sessionId);

// ===== prompt hook 快照（prompt_hook_bridge.cpp） =====

std::vector<std::shared_ptr<PromptHook>> SnapshotPromptHooks();

// Keeps the template workflow used by the capi sub-workflow registry alive so
// its component trampolines remain registered for nested workflow calls.
std::unordered_map<std::string, std::shared_ptr<Workflow>>& WorkflowInstances();

// ===== 工具/工作流 → capi tool card（registry.cpp） =====

nlohmann::json ToolInfoInputParams(const ToolInfo& info);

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

} // namespace shim
} // namespace jiuwen

#endif // JIUWEN_SHIM_DETAIL_H
