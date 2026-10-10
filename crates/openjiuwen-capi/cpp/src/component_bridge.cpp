/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Component 桥：路线 B' 的核心。
 * - Component 基类 10 个非 inline 成员的 shim 实现（虚表在 Run 处落地）；
 * - RunState（thread_local 栈）：承载 user 输入与各节点输出，
 *   供 ${user.inputs.*} / ${nodeId.field} 声明式绑定解析——对齐旧引擎
 *   “组件输入由引擎按声明求值后传入 Run”的契约；
 * - AnyValue <-> JSON 编解码；
 * - ComponentTrampoline / SwitchTrampoline：capi 组件回调 → C++ 子类 Run /
 *   分支表达式求值，是“tvservice 组件零改动跑在 Rust 引擎上”的转接头。
 */
#include "shim_detail.h"

#include <cstdlib>
#include <sstream>

namespace jiuwen {

// ============================================================
// Component 基类非 inline 成员（虚表 key function = Run）
// 注意：必须在 jiuwen 直接命名空间定义（不能在 shim 内）。
// ============================================================

ComponentResult Component::Run(const ComponentIOInfos& input, const std::shared_ptr<RuntimeContext>& context)
{
    (void)input;
    (void)context;
    return ComponentResult{};
}

void Component::NotifyTimeout(int times)
{
    (void)times;
}

void Component::NotifyCancel() {}

void Component::ProcessStreamInput(const std::shared_ptr<StreamData>& data,
                                    const std::shared_ptr<RuntimeContext>& context)
{
    // 旧基类默认体向流队列投递（StreamApi）；shim 无流队列，保持“空处理”。
    (void)data;
    (void)context;
}

bool Component::GetStreamFilter(StreamFilter& filter)
{
    (void)filter;
    return false;
}

const ComponentConfig& Component::GetConfig() const
{
    return compConfig_;
}

UserResponse Component::WaitForUserInput(const std::shared_ptr<RuntimeContext>& context, const std::string& feedback,
                                         UserInputType inputType, uint64_t timeoutMs,
                                         const std::vector<std::string>& options)
{
    (void)context;
    (void)feedback;
    (void)inputType;
    (void)timeoutMs;
    (void)options;
    // 桩：tvservice 现有组件未调用本入口；人机交互走内建 InteractionTool。
    UserResponse response;
    response.responseType = UserResponseType::ERROR;
    response.errorMessage = "shim stub: use InteractionTool for user interaction";
    return response;
}

ComponentResult Component::RemoteExecute(const std::unordered_map<std::string, AnyValue>& input,
                                         const std::string& messageName,
                                         const std::shared_ptr<RuntimeContext>& context,
                                         const std::function<void(const std::shared_ptr<StreamData>&)>& callback)
{
    (void)input;
    (void)messageName;
    (void)context;
    (void)callback;
    // 桩：shim 未接 CloudEdgeCollab（端云协同远程执行通道）。
    ComponentResult result;
    result.code = -1;
    result.message = "shim stub: remote execute is not wired";
    return result;
}

bool Component::StreamOutput(const std::shared_ptr<StreamData>& data,
                             const std::shared_ptr<RuntimeContext>& context) const
{
    // 桩：无流队列可写。返回 true 让组件侧不因投递失败而中断（见 README 桩清单）。
    (void)data;
    (void)context;
    return true;
}

bool Component::RecordAdditionalInfo(const std::shared_ptr<RuntimeContext>& context,
                                     const std::string& debugInfo) const
{
    (void)context;
    (void)debugInfo;
    return true;
}

namespace shim {

// ============================================================
// RunState：thread_local 运行栈
// ============================================================

namespace {
thread_local std::vector<RunState*>* g_runStack = nullptr;
} // namespace

RunState* CurrentRun()
{
    return (g_runStack != nullptr && !g_runStack->empty()) ? g_runStack->back() : nullptr;
}

void PushRunState(RunState* state)
{
    if (g_runStack == nullptr) {
        g_runStack = new std::vector<RunState*>();
    }
    g_runStack->push_back(state);
}

void PopRunState()
{
    if (g_runStack != nullptr && !g_runStack->empty()) {
        g_runStack->pop_back();
    }
}

// ============================================================
// AnyValue <-> JSON 编解码
// ============================================================

nlohmann::json AnyValueToJson(const AnyValue& value)
{
    const AnyValueBase& v = value.getValue();
    switch (v.index()) {
        case 0: return nullptr;
        case 1: return std::get<bool>(v);
        case 2: return std::string(1, std::get<char>(v));
        case 3: return static_cast<int64_t>(std::get<unsigned char>(v));
        case 4: return std::string(1, static_cast<char>(std::get<wchar_t>(v)));
        case 5: {
            const char* s = std::get<const char*>(v);
            return std::string(s != nullptr ? s : "");
        }
        case 6: {
            char* s = std::get<char*>(v);
            return std::string(s != nullptr ? s : "");
        }
        case 7: return std::get<int32_t>(v);
        case 8: return std::get<uint32_t>(v);
        case 9: return std::get<int64_t>(v);
        case 10: return std::get<uint64_t>(v);
        case 11: return std::get<float>(v);
        case 12: return std::get<double>(v);
        case 13: return std::get<std::string>(v);
        case 14: return std::get<JsonString>(v).str();
        case 15: {
            nlohmann::json array = nlohmann::json::array();
            for (const auto& item : std::get<VectorAnyValue>(v)) {
                array.push_back(AnyValueToJson(item));
            }
            return array;
        }
        case 16: {
            nlohmann::json object = nlohmann::json::object();
            for (const auto& entry : std::get<StringUnorderedMap>(v)) {
                object[entry.first] = AnyValueToJson(entry.second);
            }
            return object;
        }
        case 17: // shared_ptr<BaseMessage>：不跨 ABI，退化为 null
        case 18: // vector<shared_ptr<BaseMessage>>：同上
        case 30: // shared_ptr<any>：同上
            return nullptr;
        case 19: {
            nlohmann::json object = nlohmann::json::object();
            for (const auto& entry : std::get<StringStringUnorderedMap>(v)) {
                object[entry.first] = entry.second;
            }
            return object;
        }
        case 20: {
            nlohmann::json object = nlohmann::json::object();
            for (const auto& entry : std::get<StringCharPtrUnorderedMap>(v)) {
                object[entry.first] = std::string(entry.second != nullptr ? entry.second : "");
            }
            return object;
        }
        case 21: {
            nlohmann::json object = nlohmann::json::object();
            for (const auto& entry : std::get<StringStringMap>(v)) {
                object[entry.first] = entry.second;
            }
            return object;
        }
        case 22: {
            nlohmann::json object = nlohmann::json::object();
            for (const auto& entry : std::get<StringCharPtrMap>(v)) {
                object[entry.first] = std::string(entry.second != nullptr ? entry.second : "");
            }
            return object;
        }
        case 23: {
            nlohmann::json array = nlohmann::json::array();
            for (const auto& item : std::get<VectorString>(v)) {
                array.push_back(item);
            }
            return array;
        }
        case 24: {
            nlohmann::json array = nlohmann::json::array();
            for (const auto& item : std::get<VectorCharPtr>(v)) {
                array.push_back(std::string(item != nullptr ? item : ""));
            }
            return array;
        }
        case 25: {
            nlohmann::json object = nlohmann::json::object();
            for (const auto& entry : std::get<StringMap>(v)) {
                object[entry.first] = AnyValueToJson(entry.second);
            }
            return object;
        }
        case 26: {
            nlohmann::json object = nlohmann::json::object();
            for (const auto& entry :
                 std::get<std::unordered_map<std::string, std::unordered_map<std::string, jiuwen::AnyValue>>>(v)) {
                nlohmann::json inner = nlohmann::json::object();
                for (const auto& innerEntry : entry.second) {
                    inner[innerEntry.first] = AnyValueToJson(innerEntry.second);
                }
                object[entry.first] = inner;
            }
            return object;
        }
        case 27: {
            nlohmann::json array = nlohmann::json::array();
            for (const auto& item : std::get<VectorToolInfo>(v)) {
                nlohmann::json tool = nlohmann::json::object();
                tool["name"] = item.name;
                tool["description"] = item.description;
                array.push_back(tool);
            }
            return array;
        }
        case 28: {
            nlohmann::json array = nlohmann::json::array();
            for (const auto& item : std::get<VectorStringAnyUnorderedMap>(v)) {
                nlohmann::json object = nlohmann::json::object();
                for (const auto& entry : item) {
                    object[entry.first] = AnyValueToJson(entry.second);
                }
                array.push_back(object);
            }
            return array;
        }
        case 29: {
            nlohmann::json array = nlohmann::json::array();
            for (const auto& item : std::get<VectorStringStringUnorderedMap>(v)) {
                nlohmann::json object = nlohmann::json::object();
                for (const auto& entry : item) {
                    object[entry.first] = entry.second;
                }
                array.push_back(object);
            }
            return array;
        }
        default: return nullptr;
    }
}

AnyValue JsonToAnyValue(const nlohmann::json& value)
{
    switch (value.type()) {
        case nlohmann::json::value_t::null:
            return AnyValue(nullptr);
        case nlohmann::json::value_t::boolean:
            return AnyValue(value.get<bool>());
        case nlohmann::json::value_t::number_integer:
            return AnyValue(value.get<int64_t>());
        case nlohmann::json::value_t::number_unsigned:
            return AnyValue(value.get<uint64_t>());
        case nlohmann::json::value_t::number_float:
            return AnyValue(value.get<double>());
        case nlohmann::json::value_t::string:
            return AnyValue(value.get<std::string>());
        case nlohmann::json::value_t::array: {
            VectorAnyValue items;
            items.reserve(value.size());
            for (const auto& item : value) {
                items.push_back(JsonToAnyValue(item));
            }
            return AnyValue(std::move(items));
        }
        case nlohmann::json::value_t::object:
        default:
            // 对象折衷：保真序列化为 JsonString（组件按字符串消费，跨 ABI 不丢内容）。
            return AnyValue(JsonString(value.dump()));
    }
}

std::string JsonToString(const nlohmann::json& value)
{
    if (value.is_string()) {
        return value.get<std::string>();
    }
    if (value.is_boolean()) {
        return value.get<bool>() ? "true" : "false";
    }
    if (value.is_number_integer()) {
        return std::to_string(value.get<int64_t>());
    }
    if (value.is_number_unsigned()) {
        return std::to_string(value.get<uint64_t>());
    }
    if (value.is_number_float()) {
        return value.dump();
    }
    if (value.is_null()) {
        return "";
    }
    return value.dump();
}

std::string AnyValueToString(const AnyValue& value)
{
    if (auto s = value.get<std::string>()) {
        return *s;
    }
    if (auto js = value.get<JsonString>()) {
        return js->str();
    }
    if (auto c = value.get<const char*>()) {
        return (*c != nullptr) ? std::string(*c) : std::string();
    }
    if (auto b = value.get<bool>()) {
        return *b ? "true" : "false";
    }
    return "";
}

// ============================================================
// 声明式绑定解析：${user.inputs.a.b} / ${nodeId.field.sub}
// ============================================================

namespace {

// 按引用取 JSON 值（保类型），供 ResolveBindingValue 消费。
nlohmann::json ResolveRefJson(const std::string& ref, const RunState& run)
{
    static const std::string userPrefix = "user.inputs.";
    nlohmann::json current;
    std::string path;
    if (ref.rfind(userPrefix, 0) == 0) {
        current = run.userInputs;
        path = ref.substr(userPrefix.size());
    } else {
        const auto dot = ref.find('.');
        if (dot == std::string::npos) {
            return nlohmann::json();
        }
        const auto it = run.nodeOutputs.find(ref.substr(0, dot));
        if (it == run.nodeOutputs.end()) {
            return nlohmann::json();
        }
        current = it->second;
        path = ref.substr(dot + 1);
    }
    // 逐段下钻：对象 key / 数组下标
    std::string token;
    std::istringstream stream(path);
    while (std::getline(stream, token, '.')) {
        if (token.empty()) {
            return nlohmann::json();
        }
        if (current.is_object() && current.contains(token)) {
            current = current[token];
        } else if (current.is_array()) {
            char* end = nullptr;
            const long index = std::strtol(token.c_str(), &end, 10);
            if (end == nullptr || *end != '\0' || index < 0 ||
                static_cast<size_t>(index) >= current.size()) {
                return nlohmann::json();
            }
            current = current[static_cast<size_t>(index)];
        } else {
            return nlohmann::json();
        }
    }
    return current;
}

std::string Trim(const std::string& s)
{
    const auto begin = s.find_first_not_of(" \t\r\n");
    if (begin == std::string::npos) {
        return "";
    }
    const auto end = s.find_last_not_of(" \t\r\n");
    return s.substr(begin, end - begin + 1);
}

std::string Unquote(const std::string& s)
{
    std::string t = Trim(s);
    if (t.size() >= 2 && t.front() == '"' && t.back() == '"') {
        return t.substr(1, t.size() - 2);
    }
    return t;
}

std::vector<std::string> SplitKeep(const std::string& s, const std::string& sep)
{
    std::vector<std::string> parts;
    std::string current;
    for (std::size_t i = 0; i < s.size();) {
        if (s.compare(i, sep.size(), sep) == 0) {
            parts.push_back(current);
            current.clear();
            i += sep.size();
        } else {
            current += s[i];
            i += 1;
        }
    }
    parts.push_back(current);
    return parts;
}

// 单个比较原子：lhs == "rhs" / lhs != "rhs" / 裸 token（非空即真）。
bool EvalComparison(const std::string& atom)
{
    auto eqPos = atom.find("==");
    auto nePos = atom.find("!=");
    std::size_t pos = std::string::npos;
    bool isEq = false;
    if (eqPos != std::string::npos && (nePos == std::string::npos || eqPos < nePos)) {
        pos = eqPos;
        isEq = true;
    } else if (nePos != std::string::npos) {
        pos = nePos;
        isEq = false;
    }
    if (pos == std::string::npos) {
        const std::string token = Unquote(atom);
        return !token.empty();
    }
    const std::string lhs = Unquote(atom.substr(0, pos));
    const std::string rhs = Unquote(atom.substr(pos + 2));
    return isEq ? (lhs == rhs) : (lhs != rhs);
}

} // namespace

// 分支表达式求值：${...} 引用替换后按 || / && / == / != 求值。
static bool EvalBranchExpr(const std::string& rawExpr, const RunState& run)
{
    // 1) 替换全部 ${...}
    std::string expr;
    expr.reserve(rawExpr.size());
    for (std::size_t i = 0; i < rawExpr.size();) {
        if (rawExpr.compare(i, 2, "${") == 0) {
            const auto end = rawExpr.find('}', i);
            if (end == std::string::npos) {
                expr += rawExpr.substr(i);
                break;
            }
            expr += JsonToString(ResolveRefJson(rawExpr.substr(i + 2, end - i - 2), run));
            i = end + 1;
        } else {
            expr += rawExpr[i];
            i += 1;
        }
    }
    // 2) || 分组（优先级低于 &&）
    for (const auto& orPart : SplitKeep(expr, "||")) {
        bool andValue = true;
        for (const auto& andPart : SplitKeep(orPart, "&&")) {
            if (!EvalComparison(andPart)) {
                andValue = false;
                break;
            }
        }
        if (andValue) {
            return true;
        }
    }
    return false;
}

// 声明式输入的取值：单个 ${...} 引用按类型解析，其余按字面量字符串。
static AnyValue ResolveBindingValue(const std::string& expr, const RunState& run)
{
    if (expr.size() > 3 && expr.compare(0, 2, "${") == 0 && expr.back() == '}' &&
        expr.find("${", 2) == std::string::npos) {
        return JsonToAnyValue(ResolveRefJson(expr.substr(2, expr.size() - 3), run));
    }
    return AnyValue(expr);
}

// ============================================================
// 组件 trampoline（capi 回调 → C++ 子类 Run）
// ============================================================

namespace {

struct ComponentTrampoline {
    std::string workflowId;
    std::string nodeId;
    std::string type; // 懒查 ComponentCreators()
    ComponentConfig config;
    std::mutex mutex;
    std::unique_ptr<Component> instance; // 首次 run 创建，图内复用（对齐旧引擎）
};

struct SwitchTrampoline {
    std::string nodeId;
    std::vector<std::pair<std::string, std::string>> branches; // branchId -> 表达式
};

openjiuwen_status ComponentRunTrampoline(void* userdata, openjiuwen_json_view input,
                                         openjiuwen_owned_json* output, openjiuwen_error* error)
{
    try {
    // 输入绑定一律从 RunState 解析（旧引擎契约：组件只收“声明并求值后”的输入），
    // 引擎传入的裸 payload（上游输出）不直接透传。
    (void)input;
    auto* self = static_cast<ComponentTrampoline*>(userdata);
    std::lock_guard<std::mutex> callLock(self->mutex);
    RunState* run = CurrentRun();
    if (run == nullptr) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 "shim: component '" + self->nodeId + "' executed outside of a workflow run");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
    // 1) 懒建组件实例（运行期才查注册表，对齐旧引擎“建图成功、缺类型跑时失败”）
    if (self->instance == nullptr) {
        ComponentCreatorFn creator;
        {
            std::lock_guard<std::mutex> lock(ShimMutex());
            const auto it = ComponentCreators().find(self->type);
            if (it != ComponentCreators().end()) {
                creator = it->second.creator;
            }
        }
        if (!creator) {
            SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                     "shim: component type '" + self->type + "' is not registered");
            return OPENJIUWEN_STATUS_CALLBACK_ERROR;
        }
        self->instance = creator(self->config);
        if (self->instance == nullptr) {
            SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                     "shim: creator for component type '" + self->type + "' returned null");
            return OPENJIUWEN_STATUS_CALLBACK_ERROR;
        }
    }
    // 2) 声明式输入解析
    ComponentIOInfos ioInfos;
    for (const auto& entry : self->config.inputs) {
        ioInfos[entry.first] = ResolveBindingValue(AnyValueToString(entry.second), *run);
    }
    // 3) 执行 Run（RuntimeContext 来自本轮 RunState）
    ComponentResult result = self->instance->Run(ioInfos, run->context);
    if (result.code != 0) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 result.message.empty() ? ("shim: component '" + self->nodeId + "' Run failed") : result.message);
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
    // 4) 输出 → JSON，登记到 RunState（供下游 ${nodeId.field} 绑定）
    nlohmann::json outJson = nlohmann::json::object();
    for (const auto& entry : result.componentOutput) {
        outJson[entry.first] = AnyValueToJson(entry.second);
    }
    run->nodeOutputs[self->nodeId] = outJson;
    return WriteJson(outJson.dump(), output, error);
    } catch (const std::exception& ex) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 std::string("shim: component '") + static_cast<ComponentTrampoline*>(userdata)->nodeId +
                     "' threw: " + ex.what());
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    } catch (...) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR, "shim: component callback threw");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
}

openjiuwen_status SwitchRunTrampoline(void* userdata, openjiuwen_json_view input,
                                      openjiuwen_owned_json* output, openjiuwen_error* error)
{
    try {
    (void)input;
    auto* self = static_cast<SwitchTrampoline*>(userdata);
    RunState* run = CurrentRun();
    if (run == nullptr) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 "shim: switch '" + self->nodeId + "' executed outside of a workflow run");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
    // 非空表达式分支先判，default（空表达式）兜底——branches 是 unordered_map，
    // 旧内核同样无序遍历，语义等价于“default 最后”。
    const std::string* selected = nullptr;
    for (const auto& branch : self->branches) {
        if (branch.second.empty()) {
            continue;
        }
        if (EvalBranchExpr(branch.second, *run)) {
            selected = &branch.first;
            break;
        }
    }
    if (selected == nullptr) {
        for (const auto& branch : self->branches) {
            if (branch.second.empty()) {
                selected = &branch.first;
                break;
            }
        }
    }
    if (selected == nullptr) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 "shim: switch '" + self->nodeId + "' has no matching branch");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
    nlohmann::json outJson = nlohmann::json::object();
    outJson["_branch"] = *selected;
    return WriteJson(outJson.dump(), output, error);
    } catch (const std::exception& ex) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR,
                 std::string("shim: switch '") + static_cast<SwitchTrampoline*>(userdata)->nodeId +
                     "' threw: " + ex.what());
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    } catch (...) {
        SetError(error, OPENJIUWEN_STATUS_CALLBACK_ERROR, "shim: switch callback threw");
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
}

void DestroyComponentTrampoline(void* userdata)
{
    delete static_cast<ComponentTrampoline*>(userdata);
}

void DestroySwitchTrampoline(void* userdata)
{
    delete static_cast<SwitchTrampoline*>(userdata);
}

} // namespace

// ============================================================
// 节点注册：ComponentConfig → capi workflow 节点 + trampoline 组件
// ============================================================

bool RegisterWorkflowNode(openjiuwen_workflow* workflow, const std::string& workflowId,
                          const ComponentConfig& config, std::vector<std::string>* registeredKeys,
                          std::string* error)
{
    const auto fail = [error](const std::string& message) {
        if (error != nullptr) {
            *error = message;
        }
        return false;
    };
    if (workflow == nullptr) {
        return fail("shim: workflow handle is null");
    }
    if (config.id.empty()) {
        return fail("shim: component config has an empty id");
    }
    const bool isSwitch = (config.type == "jiuwen.switchCase" || config.type == "switchCase");
    const std::string registryKey = workflowId + "/" + config.id;

    openjiuwen_component_callbacks callbacks{};
    callbacks.struct_size = sizeof(callbacks);
    if (isSwitch) {
        auto* trampoline = new SwitchTrampoline();
        trampoline->nodeId = config.id;
        for (const auto& branch : config.branches) {
            trampoline->branches.emplace_back(branch.first, branch.second);
        }
        callbacks.userdata = trampoline;
        callbacks.run = &SwitchRunTrampoline;
        callbacks.destroy = &DestroySwitchTrampoline;
    } else {
        auto* trampoline = new ComponentTrampoline();
        trampoline->workflowId = workflowId;
        trampoline->nodeId = config.id;
        trampoline->type = config.type;
        trampoline->config = config;
        callbacks.userdata = trampoline;
        callbacks.run = &ComponentRunTrampoline;
        callbacks.destroy = &DestroyComponentTrampoline;
    }

    ErrorSlot err;
    openjiuwen_component* handle = nullptr;
    if (openjiuwen_component_new(Sv(registryKey), Sv(config.name), Sv(config.type), &callbacks, &handle,
                                 err.ptr()) != OPENJIUWEN_STATUS_OK) {
        if (callbacks.destroy != nullptr) {
            callbacks.destroy(callbacks.userdata);
        }
        return fail("openjiuwen_component_new failed: " + err.Message());
    }
    // 注册到进程级 registry（组件 Arc 由 registry 持有），随后释放本地句柄。
    if (openjiuwen_resource_register_component(handle, err.ptr()) != OPENJIUWEN_STATUS_OK) {
        openjiuwen_component_free(handle);
        return fail("openjiuwen_resource_register_component failed: " + err.Message());
    }
    openjiuwen_component_free(handle);

    // 节点 JSON：id 保持业务语义（绑定表达式引用的是节点 id），ref 指向注册键。
    nlohmann::json node = nlohmann::json::object();
    node["id"] = config.id;
    node["type"] = "component";
    node["ref"] = registryKey;
    if (openjiuwen_workflow_add_component(workflow, Jv(node.dump()), err.ptr()) != OPENJIUWEN_STATUS_OK) {
        (void)openjiuwen_resource_unregister_component(Sv(registryKey), err.ptr());
        return fail("openjiuwen_workflow_add_component failed: " + err.Message());
    }
    if (registeredKeys != nullptr) {
        registeredKeys->push_back(registryKey);
    }
    return true;
}

bool UnregisterWorkflowNode(const std::string& registryKey)
{
    ErrorSlot err;
    const openjiuwen_status status =
        openjiuwen_resource_unregister_component(Sv(registryKey), err.ptr());
    return status == OPENJIUWEN_STATUS_OK || status == OPENJIUWEN_STATUS_NOT_FOUND;
}

} // namespace shim
} // namespace jiuwen
