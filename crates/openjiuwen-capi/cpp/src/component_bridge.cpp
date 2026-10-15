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

#include <atomic>
#include <cstdlib>
#include <sstream>
#include <future>
#include <thread>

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
    // 与旧基类对齐的默认体：旧内核把流输入投到组件自身的输入队列（引擎流
    // 总线驱动，仅子工作流组件有实际消费方）；capi 引擎是单次输入执行，
    // 没有持续投递的流数据源，因此默认体保持空处理——子类覆写不受影响。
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
    // 真实现：经 capi InteractionBroker（openjiuwen_interaction_wait）阻塞等待
    // 消费方调 SubmitUserInputResponse 回填。interaction 事件通过组件流作用域
    // （InvokeWorkflow 的 stream callback）送出引擎，因此只有带流回调的
    // workflow 执行上下文可用；组件独立调用时显式 ERROR。
    UserResponse response;
    response.responseType = UserResponseType::ERROR;
    if (context == nullptr || context->sessionId.empty()) {
        response.errorMessage = "shim: WaitForUserInput requires a RuntimeContext with a session id";
        return response;
    }
    auto ownedScope = shim::ContextStreamScope(context);
    const shim::ComponentStreamScope* scope = ownedScope ? ownedScope.get() : shim::CurrentComponentStreamScope();
    if (scope == nullptr || !scope->emitter) {
        response.errorMessage = "shim: no interaction channel (the workflow run has no stream callback)";
        return response;
    }
    openjiuwen_runtime* runtime = shim::EnsureRuntime();
    if (runtime == nullptr) {
        response.errorMessage = "shim: runtime is not initialized";
        return response;
    }
    nlohmann::json request = nlohmann::json::object();
    request["feedback"] = feedback;
    request["inputType"] = static_cast<int>(inputType);
    request["timeoutMs"] = timeoutMs;
    request["options"] = options;
    shim::OwnedJsonRef out;
    shim::ErrorSlot err;
    // userdata 只在 trampoline 内读取（sessionId/agentId/emitter），不修改。
    if (openjiuwen_interaction_wait(runtime, shim::Sv(context->sessionId), shim::Sv(context->agentId),
                                    shim::Jv(request.dump()), &shim::InteractionEmitTrampoline,
                                    const_cast<shim::ComponentStreamScope*>(scope), out.ptr(),
                                    err.ptr())
        != OPENJIUWEN_STATUS_OK) {
        response.errorMessage = err.Message().empty() ? "shim: interaction wait failed" : err.Message();
        return response;
    }
    const nlohmann::json reply = out.Parse();
    int responseType = reply.value("responseType", static_cast<int>(UserResponseType::ERROR));
    if (responseType < static_cast<int>(UserResponseType::SUCCESS)
        || responseType > static_cast<int>(UserResponseType::ERROR)) {
        responseType = static_cast<int>(UserResponseType::ERROR);
    }
    response.responseType = static_cast<UserResponseType>(responseType);
    response.userInput = reply.value("userInput", std::string());
    response.errorMessage = reply.value("errorMessage", std::string());
    return response;
}

ComponentResult Component::RemoteExecute(const std::unordered_map<std::string, AnyValue>& input,
                                         const std::string& messageName,
                                         const std::shared_ptr<RuntimeContext>& context,
                                         const std::function<void(const std::shared_ptr<StreamData>&)>& callback)
{
    (void)input;
    (void)messageName;
    (void)callback;
    // Preserve the supplied original CloudEdgeCollab's empty result.
    ComponentResult result;
    if (!context) {
        result.code = -1;
        result.message = "[runner] context is nullptr";
    }
    return result;
}

bool Component::StreamOutput(const std::shared_ptr<StreamData>& data,
                             const std::shared_ptr<RuntimeContext>& context) const
{
    // 真实现：读 workflow 执行线程的组件流作用域（InvokeWorkflow 的 stream
    // callback）投递；调用方未传回调时丢弃 + 一次性 WARN 留痕。旧内核把数据
    // 写进全局流总线（按 mode 分队列），capi 引擎的对应终点就是消费方回调。
    if (data == nullptr || context == nullptr) {
        shim::DeviceLog(6, "[jiuwen-shim] Component::StreamOutput: data or context is nullptr");
        return false;
    }
    auto ownedScope = shim::ContextStreamScope(context);
    const shim::ComponentStreamScope* scope = ownedScope ? ownedScope.get() : shim::CurrentComponentStreamScope();
    if (scope == nullptr || !scope->emitter) {
        // 可能被高频调用，仅进程内首次打一次 WARN。
        static std::atomic<bool> warned{false};
        if (!warned.exchange(true)) {
            shim::DeviceLog(5, "[jiuwen-shim] Component::StreamOutput drops data: the current"
                                " workflow run has no stream callback");
        }
        return true;
    }
    if (scope->execution && scope->execution->cancelled) return false;
    auto event = std::make_shared<StreamData>(*data);
    event->headers.emplace("componentId", compConfig_.id);
    event->headers.emplace("workflowId", context->workflowConfig.id);
    event->headers.emplace("agentId", context->agentId);
    event->headers.emplace("sessionId", context->sessionId);
    try { scope->emitter(event); } catch (...) { return false; }
    return true;
}

bool Component::RecordAdditionalInfo(const std::shared_ptr<RuntimeContext>& context,
                                     const std::string& debugInfo) const
{
    // 与旧内核语义对齐：默认体为 no-op（DEBUG_OFF 直接返回 true，调试模式
    // 也不落任何存储）；这里在非 DEBUG_OFF 时额外打一条 debug 日志留痕，比
    // 旧内核多做一点可观测性，不改变对外契约。
    if (context == nullptr) {
        shim::DeviceLog(6, "[jiuwen-shim] Component::RecordAdditionalInfo: context is nullptr");
        return false;
    }
    if (context->debugMode != DebugMode::DEBUG_OFF) {
        shim::DeviceLog(3, "[jiuwen-shim] component debug info: " + debugInfo);
    }
    return true;
}

namespace shim {

std::shared_ptr<ComponentStreamScope> ContextStreamScope(const std::shared_ptr<RuntimeContext>& context)
{
    if (!context) return {};
    auto it = context->context.find("_shim_stream_scope");
    if (it == context->context.end()) return {};
    const auto* value = std::get_if<std::shared_ptr<std::any>>(&it->second.getValue());
    if (!value || !*value) return {};
    auto scope = std::any_cast<std::shared_ptr<ComponentStreamScope>>(value->get());
    return scope ? *scope : nullptr;
}

// ============================================================
// RunState：thread_local 运行栈
// ============================================================

namespace {
thread_local std::vector<RunState*> g_runStack;
thread_local std::vector<ComponentStreamScope> g_componentStreamStack;
}

RunState* CurrentRun() { return g_runStack.empty() ? nullptr : g_runStack.back(); }
void PushRunState(RunState* state) { g_runStack.push_back(state); }
void PopRunState() { if (!g_runStack.empty()) g_runStack.pop_back(); }

const ComponentStreamScope* CurrentComponentStreamScope()
{
    return g_componentStreamStack.empty() ? nullptr : &g_componentStreamStack.back();
}
void PushComponentStreamScope(ComponentStreamScope scope) { g_componentStreamStack.push_back(std::move(scope)); }
void PopComponentStreamScope()
{
    if (!g_componentStreamStack.empty()) {
        ErasePendingInteractions(g_componentStreamStack.back().pendingInteractions);
        g_componentStreamStack.pop_back();
    }
}

int32_t InteractionEmitTrampoline(void* userdata, openjiuwen_json_view event) try
{
    // userdata = 当前 ComponentStreamScope（WaitForUserInput 传入）。
    // 事件已由 capi 侧包成旧协议形状 {"type":"interaction","data":{...}}
    //（lib.rs openjiuwen_interaction_wait，inputType 已是数字字符串）。
    // 这里：
    // 1) 取 data.interactionId 登记 PendingInteractions —— SubmitUserInputResponse
    //    据表路由回填，否则返回 13001（check.md P2c）；
    // 2) 包成 StreamData（PARTIAL_CONTENT）投给消费方回调，对齐旧内核
    //    “人机交互请求经流总线送达 UI”的通路。
    const auto* scope = static_cast<const ComponentStreamScope*>(userdata);
    if (scope == nullptr || !scope->emitter) {
        return -1;
    }
    const std::string payload = ToString(event);
    std::string interactionId;
    try {
        const nlohmann::json parsed = nlohmann::json::parse(payload);
        if (parsed.is_object() && parsed.value("type", std::string()) == "interaction" &&
            parsed.contains("data") && parsed["data"].is_object()) {
            interactionId = parsed["data"].value("interactionId", std::string());
        }
    } catch (const std::exception&) {
        // 非 JSON / 缺字段：不登记，事件仍按原样转发。
    }
    if (!interactionId.empty()) {
        RegisterPendingInteraction(interactionId, scope->controller, scope->sessionId);
        if (scope->execution) scope->execution->AddPending(interactionId);
        else scope->pendingInteractions.push_back(interactionId);
        if (scope->execution && scope->execution->cancelled) return 0;
    }
    auto data = std::make_shared<StreamData>();
    data->modes = {StreamMode::OUTPUT};
    data->code = static_cast<int>(StreamCode::PARTIAL_CONTENT);
    data->payload = payload;
    data->headers["sessionId"] = scope->sessionId;
    if (!scope->agentId.empty()) {
        data->headers["agentId"] = scope->agentId;
    }
    scope->emitter(data);
    return 0;
}
catch (...) { return -1; }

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

// 整串恰为一个 ${...} 引用（无第二个 ${）才解析；含引用字面量拼接的字符串
// 不是绑定（对齐原版 ReferenceUtils::IsVariableReference 的整串匹配口径）。
bool IsSingleReference(const std::string& expr)
{
    return expr.size() > 3 && expr.compare(0, 2, "${") == 0 && expr.back() == '}' &&
           expr.find("${", 2) == std::string::npos;
}

// 容器内是否含引用（决定是否走重建路径；无引用的输入原 AnyValue 原样透传，
// 避免类型折衷）。
bool ContainsReference(const nlohmann::json& value)
{
    if (value.is_string()) {
        return IsSingleReference(value.get_ref<const std::string&>());
    }
    if (value.is_array()) {
        for (const auto& item : value) {
            if (ContainsReference(item)) {
                return true;
            }
        }
        return false;
    }
    if (value.is_object()) {
        for (auto it = value.begin(); it != value.end(); ++it) {
            if (ContainsReference(it.value())) {
                return true;
            }
        }
        return false;
    }
    return false;
}

// 递归解析容器内的引用（原版 ReferenceUtils::ProcessAnyValue/ProcessMap/
// ProcessVector 语义）：map/vector 下钻，字符串叶子整串是单个 ${...} 引用才
// 按引用取值（保类型），其余叶子原样保留。例：{"params":{"id":"${previous.id}"}}
// 的内层引用会被解析，而不是把引用字符串原样递给组件。
nlohmann::json ResolveBindingJson(const nlohmann::json& value, const RunState& run)
{
    if (value.is_string()) {
        const std::string& expr = value.get_ref<const std::string&>();
        if (IsSingleReference(expr)) {
            return ResolveRefJson(expr.substr(2, expr.size() - 3), run);
        }
        return value;
    }
    if (value.is_array()) {
        nlohmann::json array = nlohmann::json::array();
        for (const auto& item : value) {
            array.push_back(ResolveBindingJson(item, run));
        }
        return array;
    }
    if (value.is_object()) {
        nlohmann::json object = nlohmann::json::object();
        for (auto it = value.begin(); it != value.end(); ++it) {
            object[it.key()] = ResolveBindingJson(it.value(), run);
        }
        return object;
    }
    return value;
}

// 含引用容器解析后的重建：对象/数组回到原版生态容器类型（StringUnorderedMap /
// VectorAnyValue，对齐原版 ProcessMap/ProcessVector 的重建口径），标量沿用
// 既有 JsonToAnyValue。
AnyValue JsonToTypedAnyValue(const nlohmann::json& value)
{
    if (value.is_object()) {
        StringUnorderedMap map;
        for (auto it = value.begin(); it != value.end(); ++it) {
            map[it.key()] = JsonToTypedAnyValue(it.value());
        }
        return AnyValue(std::move(map));
    }
    if (value.is_array()) {
        VectorAnyValue items;
        items.reserve(value.size());
        for (const auto& item : value) {
            items.push_back(JsonToTypedAnyValue(item));
        }
        return AnyValue(std::move(items));
    }
    return JsonToAnyValue(value);
}

// 声明式输入的取值：单个 ${...} 引用按类型解析，其余按字面量字符串。
static AnyValue ResolveBindingValue(const std::string& expr, const RunState& run)
{
    if (IsSingleReference(expr)) {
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
    std::shared_ptr<Component> instance;
};

class SubWorkflowComponent final : public Component {
public:
    explicit SubWorkflowComponent(const ComponentConfig& config) : Component(config) {}
    ComponentResult Run(const ComponentIOInfos& inputs, const std::shared_ptr<RuntimeContext>& context) override
    {
        auto reference = AnyValueToJson(compConfig_.configs.fields.at("reference"));
        auto id = reference.value("id", std::string());
        std::function<std::shared_ptr<Workflow>()> creator;
        {
            std::lock_guard<std::mutex> lock(ShimMutex());
            auto it = WorkflowCreators().find(id);
            if (it != WorkflowCreators().end()) creator = it->second.creator;
        }
        if (!creator) return {-1, "sub-workflow is not registered: " + id, {}};
        auto child = creator();
        if (!child) return {-1, "sub-workflow creator returned null", {}};
        auto version = reference.value("version", std::string());
        if (!version.empty() && version != child->GetWorkflowConfig().version)
            return {-1, "sub-workflow version is not registered", {}};
        nlohmann::json userInputs = nlohmann::json::object();
        for (const auto& entry : inputs) userInputs[entry.first] = AnyValueToJson(entry.second);
        auto scope = *CurrentComponentStreamScope();
        auto execution = CurrentRun()->execution;
        auto depth = CurrentRun()->depth + 1;
        // A nested Tokio runtime cannot be entered on the current runtime's
        // thread. The child owns its graph, context and executor until joined.
        auto result = std::async(std::launch::async, [=] {
            return RunWorkflowShim(child, userInputs, context->agentId, context->agentName,
                context->sessionId, scope.emitter, scope.controller, execution, depth, context);
        }).get();
        if (!result.ok) return {-1, result.error, {}};
        ComponentResult output;
        if (result.output.is_object()) {
            for (auto it = result.output.begin(); it != result.output.end(); ++it)
                output.componentOutput[it.key()] = JsonToAnyValue(it.value());
        }
        return output;
    }
};

// Notify a cooperative host on timeout while its Run remains on the owning
// thread. Always join the timer; never detach borrowed C++ callback state.
class ComponentAttempt {
public:
    std::atomic<bool> timedOut{false};
    ComponentAttempt(std::shared_ptr<Component> component, std::shared_ptr<WorkflowExecution> execution,
                     double seconds, int attempt) : component_(std::move(component)), execution_(std::move(execution))
    {
        {
            std::lock_guard<std::mutex> lock(execution_->mutex);
            execution_->active.push_back(component_);
        }
        if (seconds > 0) timer_ = std::thread([this, seconds, attempt] {
            std::unique_lock<std::mutex> lock(mutex_);
            if (cv_.wait_for(lock, std::chrono::duration<double>(seconds), [this] { return done_; })) return;
            timedOut = true;
            lock.unlock();
            try { component_->NotifyTimeout(attempt); } catch (...) { DeviceLog(5, "[jiuwen-shim] NotifyTimeout threw"); }
            std::vector<std::string> requests;
            { std::lock_guard<std::mutex> guard(execution_->mutex); requests = execution_->pending; }
            for (const auto& id : requests) { ErrorSlot error; openjiuwen_interaction_cancel(Sv(id), error.ptr()); }
        });
    }
    ~ComponentAttempt()
    {
        Finish();
        std::lock_guard<std::mutex> lock(execution_->mutex);
        auto& active = execution_->active;
        active.erase(std::remove(active.begin(), active.end(), component_), active.end());
    }
    void Finish()
    {
        { std::lock_guard<std::mutex> lock(mutex_); done_ = true; }
        cv_.notify_all();
        if (timer_.joinable()) timer_.join();
    }
private:
    std::shared_ptr<Component> component_;
    std::shared_ptr<WorkflowExecution> execution_;
    std::thread timer_;
    std::mutex mutex_;
    std::condition_variable cv_;
    bool done_{false};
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
    auto instance = run->components.at(self->nodeId);
    // 2) 声明式输入解析（原版递归语义：顶层字符串与嵌套容器内的引用都解析；
    //    无引用的容器原 AnyValue 原样透传，避免类型折衷）
    ComponentIOInfos ioInfos;
    for (const auto& entry : self->config.inputs) {
        auto value = AnyValueToJson(entry.second);
        if (value.is_string()) {
            ioInfos[entry.first] = ResolveBindingValue(value.get<std::string>(), *run);
        } else if (ContainsReference(value)) {
            ioInfos[entry.first] = JsonToTypedAnyValue(ResolveBindingJson(value, *run));
        } else {
            ioInfos[entry.first] = entry.second;
        }
    }
    // 3) 执行 Run（RuntimeContext 来自本轮 RunState）
    ComponentResult result;
    const auto& policy = self->config.configs.exceptionConfig;
    for (int attempt = 0; attempt <= std::max(0, policy.retryTime); ++attempt) {
        ComponentAttempt timer(instance, run->execution, policy.timeout, attempt + 1);
        if (run->execution->cancelled) { result = {-1, "workflow cancelled", {}}; break; }
        try { result = instance->Run(ioInfos, run->context); }
        catch (const std::exception& ex) { result = {-1, ex.what(), {}}; }
        catch (...) { result = {-1, "component callback threw", {}}; }
        timer.Finish();
        if (timer.timedOut) result = {-1, "component timed out", {}};
        if (result.code == 0 || run->execution->cancelled) break;
    }
    const bool succeeded = result.code == 0;
    if (run->execution->cancelled) result = {-1, "workflow cancelled", {}};
    else if (result.code != 0 && policy.type == ExceptionHandleType::RETURN_DEFAULT) {
        result.code = 0;
        result.componentOutput = policy.defaultOutputs;
    }
    else if (result.code != 0 && policy.type == ExceptionHandleType::EXCEPTION_BRANCH)
        result.code = 0;
    if (policy.type != ExceptionHandleType::INTERRUPT) {
        result.componentOutput["isSuccess"] = AnyValue(succeeded);
        result.componentOutput["errorBody"] = JsonToAnyValue(nlohmann::json{
            {"errorMessage", result.message}, {"errorCode", std::to_string(result.code)}});
    }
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

bool PrepareRunComponents(const std::vector<ComponentConfig>& configs, RunState& state, std::string& error)
{
    try {
        for (const auto& config : configs) {
            if (config.type == "jiuwen.switchCase" || config.type == "switchCase") continue;
            ComponentCreatorFn creator;
            if (config.type == "jiuwen.workflowComposite" || config.type == "workflowComposite") {
                creator = [](const auto& cfg) { return std::make_unique<SubWorkflowComponent>(cfg); };
            } else {
                std::lock_guard<std::mutex> lock(ShimMutex());
                auto it = ComponentCreators().find(config.type);
                if (it != ComponentCreators().end()) creator = it->second.creator;
            }
            if (!creator) { error = "component type is not registered: " + config.type; return false; }
            auto instance = creator(config);
            if (!instance) { error = "component creator returned null: " + config.type; return false; }
            state.components[config.id] = std::move(instance);
        }
        return true;
    } catch (const std::exception& ex) { error = ex.what(); return false; }
    catch (...) { error = "component creator threw"; return false; }
}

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
    const bool isSubWorkflow =
        (config.type == "jiuwen.workflowComposite" || config.type == "workflowComposite");
    const std::string registryKey = workflowId + "/" + config.id;

    if (isSubWorkflow) {
        // 子工作流节点（check.md P8）：原版 GraphEngine::CreateSubWorkflowComp
        // 建的是 SubWorkflowComponent；capi 引擎对应 type=workflow 节点（按
        // ref 从 workflow registry 递归执行）。子图 id 取
        // configs.fields["reference"]["id"]（原版 SubWorkflowUtils 同款路径）。
        std::string subWorkflowId;
        const auto referenceIt = config.configs.fields.find("reference");
        if (referenceIt != config.configs.fields.end()) {
            const nlohmann::json reference = AnyValueToJson(referenceIt->second);
            if (reference.is_object()) {
                subWorkflowId = reference.value("id", std::string());
            }
        }
        if (subWorkflowId.empty()) {
            return fail("shim: sub-workflow component '" + config.id + "' has no reference.id");
        }
        // 子图可达性（AddSubWorkflow 同款语义：已注册通过 / 本地定义补
        // 注册 / 未知 id 显式失败）。
        if (!EnsureSubWorkflowRegistered(subWorkflowId)) {
            return fail("shim: sub-workflow '" + subWorkflowId + "' referenced by '" + config.id +
                        "' is not registered");
        }
        // Composite nodes use the C++ binding trampoline too: it creates a
        // child context and records its output under the parent's node ID.
    }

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
