/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * 路线 B' 最小闭环自测（b5）：只用 include/ 对外编译面 + libjiuwen_core.z.so
 * （capi staticlib 已合入）——即 tvservice 的链接视角，验证：
 *
 *  1. 注册工厂组件（RegisterComponent）→ 组件实例在 Rust 引擎调度下懒建；
 *  2. C++ 子类只覆写 Run（与 tvservice 23 个组件同款姿势）→ Run 被真实调用；
 *  3. 声明式绑定：${user.inputs.*}（请求输入）与跨节点 ${nodeId.field}
 *     （非直连前驱，依赖 RunState）都被正确解析；
 *  4. jiuwen.switchCase 分支表达式（==/||/default）→ 条件边正确点火；
 *  5. Agent::InvokeWorkflow 全链路（public API 入口）；
 *  6. RegisterModel 全链路：宿主 BaseModel 经 trampoline 实现内核
 *     ModelClientFactory SPI（Agent.Invoke → react 引擎 → 宿主模型回调）；
 *  7. RegisterIntent / RegisterAgent + AddAgents（委派工具挂载）；
 *  8. 周边：AnyValue type/typeName、消息构造、ToolInfo::createToolInfo、
 *     RegisterTool/AddTools、PromptHook 注册表、TaskTraceManager。
 */
#include "Agent.h"
#include "AgentStruct.h"
#include "AnyValue.h"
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
#include "llm/Message.h"

#include <nlohmann/json.hpp>

#include <cstdio>
#include <memory>
#include <string>
#include <vector>

// ===== 计数器（跨 TU 可见，验证 Run 真实发生） =====
int g_perceiveRuns = 0;
int g_reportRuns = 0;
int g_endRuns = 0;
std::string g_reportSrc;   // report 组件收到的 src（跨节点绑定）
std::string g_endFallback; // end 组件收到的 fallback（请求输入绑定）
std::string g_endFromReport;

namespace {

int g_failures = 0;

void Check(bool condition, const std::string& what)
{
    if (condition) {
        std::fprintf(stdout, "PASS: %s\n", what.c_str());
    } else {
        g_failures += 1;
        std::fprintf(stderr, "FAIL: %s\n", what.c_str());
    }
}

// ===== 模拟 tvservice 组件：只覆写 Run =====

class DemoPerceiveComponent : public jiuwen::Component {
public:
    explicit DemoPerceiveComponent(const jiuwen::ComponentConfig& config) : Component(config) {}

    jiuwen::ComponentResult Run(const jiuwen::ComponentIOInfos& input,
                                const std::shared_ptr<jiuwen::RuntimeContext>& context) override
    {
        (void)context;
        g_perceiveRuns += 1;
        jiuwen::ComponentResult result;
        std::string app = "unknown";
        const auto it = input.find("app");
        if (it != input.end()) {
            if (auto s = it->second.get<std::string>()) {
                app = *s;
            }
        }
        result.componentOutput["app"] = jiuwen::AnyValue(app);
        result.componentOutput["perceived"] = jiuwen::AnyValue(std::string("tv"));
        return result;
    }
};

class DemoReportComponent : public jiuwen::Component {
public:
    explicit DemoReportComponent(const jiuwen::ComponentConfig& config) : Component(config) {}

    jiuwen::ComponentResult Run(const jiuwen::ComponentIOInfos& input,
                                const std::shared_ptr<jiuwen::RuntimeContext>& context) override
    {
        (void)context;
        g_reportRuns += 1;
        jiuwen::ComponentResult result;
        const auto it = input.find("src");
        if (it != input.end()) {
            if (auto s = it->second.get<std::string>()) {
                g_reportSrc = *s;
            }
        }
        result.componentOutput["done"] = jiuwen::AnyValue(std::string("report_done"));
        return result;
    }
};

class DemoEndComponent : public jiuwen::Component {
public:
    explicit DemoEndComponent(const jiuwen::ComponentConfig& config) : Component(config) {}

    jiuwen::ComponentResult Run(const jiuwen::ComponentIOInfos& input,
                                const std::shared_ptr<jiuwen::RuntimeContext>& context) override
    {
        (void)context;
        g_endRuns += 1;
        jiuwen::ComponentResult result;
        const auto fallback = input.find("fallback");
        if (fallback != input.end()) {
            if (auto s = fallback->second.get<std::string>()) {
                g_endFallback = *s;
            }
        }
        const auto fromReport = input.find("from_report");
        if (fromReport != input.end()) {
            if (auto s = fromReport->second.get<std::string>()) {
                g_endFromReport = *s;
            }
        }
        result.componentOutput["final"] = jiuwen::AnyValue(g_endFromReport);
        return result;
    }
};

// ===== 模拟 tvservice trace 子类 =====

class DemoTrace : public common::BaseTrace {
public:
    DemoTrace()
    {
        type = common::TraceType::COMPONENT;
        input = "in";
        output = "out";
    }
    const char* TraceName() const override { return "DemoTrace"; }
    void Print(int indent) const override
    {
        std::fprintf(stdout, "%*s%s %s\n", indent, "", TraceName(), traceId.c_str());
    }
    common::SpanView ToSpanView() const override
    {
        common::SpanView view;
        view.type = "COMPONENT";
        view.input = input;
        view.output = output;
        return view;
    }
};

// ===== 模拟 tvservice hook =====

class DemoHook : public jiuwen::PromptHook {
public:
    LlmMessageList BuildExtraMessages(const std::string& requestId) override
    {
        (void)requestId;
        LlmMessageList messages;
        messages.push_back(std::make_shared<jiuwen::SystemMessage>("screen: tv-home"));
        return messages;
    }
};

// ===== 模拟宿主模型（RegisterModel 注入的 BaseModel 实现） =====

int g_hostModelInvokes = 0;
std::string g_hostModelLastUserQuery;

class DemoHostModel : public jiuwen::BaseModel {
public:
    explicit DemoHostModel(const jiuwen::ModelConfig& config) : BaseModel(config) {}

    std::shared_ptr<jiuwen::AIMessage> Invoke(
        const std::map<std::string, jiuwen::AnyValue>& content,
        const std::function<void(const std::string&, int, jiuwen::StreamCode)>& callback) override
    {
        (void)callback;
        g_hostModelInvokes += 1;
        // 原版 wire：content["messages"] 持 vector<shared_ptr<BaseMessage>>。
        std::string lastUserQuery;
        if (auto messages = content.at("messages")
                                .get<std::vector<std::shared_ptr<jiuwen::BaseMessage>>>()) {
            for (const std::shared_ptr<jiuwen::BaseMessage>& message : *messages) {
                if (message != nullptr && message->role == "user") {
                    lastUserQuery = message->content;
                }
            }
        }
        g_hostModelLastUserQuery = lastUserQuery;
        auto reply = std::make_shared<jiuwen::AIMessage>("host-model-ok: " + lastUserQuery);
        jiuwen::UsageMetadata usage;
        usage.promptTokens = 7;
        usage.completionTokens = 5;
        usage.totalTokens = 12;
        usage.modelName = "shim_demo_host";
        reply->usageMetadata = usage;
        return reply;
    }
};

// ===== 模拟 tvservice 建图（o_x → s_sw → 分支 → o_end 模式） =====

// AnyValue 的构造函数全部为 explicit，绑定表达式需显式构造（tvservice 侧同）。
const auto expr = [](const char* e) { return jiuwen::AnyValue(std::string(e)); };

std::shared_ptr<jiuwen::Workflow> BuildDemoWorkflow()
{
    auto workflow = std::make_shared<jiuwen::Workflow>(
        jiuwen::WorkflowConfig{"demo_wf", "demo workflow", "1.0", "shim selftest graph"});

    jiuwen::ComponentConfig perceive;
    perceive.id = "n_perceive";
    perceive.name = "perceive";
    perceive.type = "demo.perceive";
    perceive.inputs["app"] = expr("${user.inputs.systemFields.app}"); // 请求输入绑定

    jiuwen::ComponentConfig report;
    report.id = "n_report";
    report.name = "report";
    report.type = "demo.report";
    report.inputs["src"] = expr("${n_perceive.app}"); // 跨节点绑定（n_perceive 非直连前驱）

    jiuwen::ComponentConfig end;
    end.id = "n_end";
    end.name = "end";
    end.type = "demo.end";
    end.inputs["fallback"] = expr("${user.inputs.systemFields.fallback}"); // 请求输入（下游节点）
    end.inputs["from_report"] = expr("${n_report.done}");                  // 前驱输出绑定

    jiuwen::ComponentConfig switchNode;
    switchNode.id = "n_switch";
    switchNode.name = "switch";
    switchNode.type = "jiuwen.switchCase";
    switchNode.branches["ok"] = "${n_perceive.perceived} == \"tv\"";
    switchNode.branches["other"] = ""; // default

    const bool added = workflow->AddComponent(perceive) && workflow->AddComponent(report) &&
                       workflow->AddComponent(end) && workflow->AddComponent(switchNode);
    if (!added) {
        return nullptr;
    }
    const bool connected = workflow->AddConnect("n_perceive", "n_switch") &&
                           workflow->AddConditionConnect("n_switch", "ok", "n_report") &&
                           workflow->AddConditionConnect("n_switch", "other", "n_end") &&
                           workflow->AddConnect("n_report", "n_end");
    if (!connected) {
        return nullptr;
    }
    return workflow;
}

} // namespace

int main()
{
    std::fprintf(stdout, "=== jiuwen-core shim (route B') selftest ===\n");

    // ---- 1) AnyValue 元信息 ----
    jiuwen::AnyValue text(std::string("hello"));
    Check(text.type() == jiuwen::Type::String && text.typeName() == "std::string",
          "AnyValue string type/typeName");
    jiuwen::AnyValue number(static_cast<int64_t>(42));
    Check(number.type() == jiuwen::Type::Int64, "AnyValue int64 type");
    jiuwen::AnyValue empty;
    Check(empty.is_null() && empty.type() == jiuwen::Type::Null, "AnyValue default is null");

    // ---- 2) 消息构造（非 inline 构造函数落地） ----
    jiuwen::SystemMessage systemMessage("sys");
    jiuwen::UserMessage userMessage("hi");
    jiuwen::ToolResultMessage toolResultMessage("t", "c1", "ok");
    Check(systemMessage.role == "system" && userMessage.role == "user" && toolResultMessage.role == "tool",
          "message roles (system/user/tool)");

    // ---- 3) 工厂组件注册（模拟 REGISTER_COMPONENT） ----
    const jiuwen::ErrorCode rc1 = jiuwen::ResourceManager::GetInstance().RegisterComponent(
        "demo.perceive", "1.0",
        [](const jiuwen::ComponentConfig& cfg) { return std::make_unique<DemoPerceiveComponent>(cfg); });
    const jiuwen::ErrorCode rc2 = jiuwen::ResourceManager::GetInstance().RegisterComponent(
        "demo.report", "1.0",
        [](const jiuwen::ComponentConfig& cfg) { return std::make_unique<DemoReportComponent>(cfg); });
    const jiuwen::ErrorCode rc3 = jiuwen::ResourceManager::GetInstance().RegisterComponent(
        "demo.end", "1.0",
        [](const jiuwen::ComponentConfig& cfg) { return std::make_unique<DemoEndComponent>(cfg); });
    Check(rc1 == jiuwen::ErrorCode::SUCCESS && rc2 == jiuwen::ErrorCode::SUCCESS &&
              rc3 == jiuwen::ErrorCode::SUCCESS,
          "RegisterComponent x3");

    // ---- 4) 工作流注册（模拟 RegisterWorkflow：工厂 + ToolInfo） ----
    jiuwen::ToolInfo workflowInfo = jiuwen::ToolInfo::createToolInfo("demo_wf", "demo workflow", {});
    const jiuwen::ErrorCode rw =
        jiuwen::ResourceManager::GetInstance().RegisterWorkflow(workflowInfo, &BuildDemoWorkflow);
    Check(rw == jiuwen::ErrorCode::SUCCESS, "RegisterWorkflow");
    Check(workflowInfo.parametersSchema.param.find("\"type\":\"object\"") != std::string::npos,
          "ToolInfo::createToolInfo schema");

    // ---- 5) Agent::InvokeWorkflow：最小闭环主链路 ----
    auto agentConfig = std::make_shared<jiuwen::AgentConfig>();
    agentConfig->id = "demo_agent";
    agentConfig->name = "demo_agent";
    agentConfig->description = "shim selftest agent";
    jiuwen::Agent agent(agentConfig);

    auto request = std::make_shared<jiuwen::WorkflowRequest>();
    request->sessionId = "session-1";
    request->requestId = "request-1";
    request->workflowId = "demo_wf";
    request->query = "open tv";
    jiuwen::StringUnorderedMap systemFields;
    systemFields.emplace("app", jiuwen::AnyValue(std::string("tvhome")));
    systemFields.emplace("fallback", jiuwen::AnyValue(std::string("none")));
    request->inputs.emplace("systemFields", jiuwen::AnyValue(systemFields));

    std::vector<std::shared_ptr<jiuwen::StreamData>> events;
    const jiuwen::Response response = agent.InvokeWorkflow(
        request, jiuwen::StreamFilter{jiuwen::StreamMode::OUTPUT, {}},
        [&](const std::shared_ptr<jiuwen::StreamData>& data) { events.push_back(data); });

    Check(response.errorCode == jiuwen::ErrorCode::SUCCESS, "InvokeWorkflow returns SUCCESS");
    Check(response.status == jiuwen::TaskStatus::SUCCESS, "InvokeWorkflow task SUCCESS");
    Check(g_perceiveRuns == 1, "perceive Run invoked exactly once");
    Check(g_reportRuns == 1, "report Run invoked (ok branch taken)");
    Check(g_endRuns == 1, "end Run invoked");
    Check(g_reportSrc == "tvhome", "cross-node binding ${n_perceive.app} resolved");
    Check(g_endFallback == "none", "request-input binding ${user.inputs.systemFields.fallback} resolved");
    Check(g_endFromReport == "report_done", "predecessor binding ${n_report.done} resolved");

    bool finalOk = false;
    if (events.size() == 1) {
        try {
            const nlohmann::json payload = nlohmann::json::parse(events[0]->payload);
            finalOk = payload.is_object() && payload.value("final", "") == "report_done";
        } catch (const std::exception&) {
            finalOk = false;
        }
    }
    Check(events.size() == 1, "single MESSAGE_END stream event");
    Check(finalOk, "workflow output = end component output (final=report_done)");

    // ---- 6) 二次执行：新图 + 新组件实例（对齐旧 WorkflowFactory 语义） ----
    g_perceiveRuns = 0;
    const jiuwen::Response response2 = agent.InvokeWorkflow(
        request, jiuwen::StreamFilter{jiuwen::StreamMode::OUTPUT, {}},
        [&](const std::shared_ptr<jiuwen::StreamData>& data) { (void)data; });
    Check(response2.errorCode == jiuwen::ErrorCode::SUCCESS && g_perceiveRuns == 1,
          "second InvokeWorkflow rebuilds graph (fresh component instance)");

    // ---- 7) 工具注册 + 挂载 ----
    // params tuple 顺序与原版 ToolInfoBuilder 一致：（名称、描述、类型、必填）。
    jiuwen::ToolInfo toolInfo = jiuwen::ToolInfo::createToolInfo(
        "demo_echo", "echo tool",
        {{"text", "text to echo", "string", true}});
    const jiuwen::ErrorCode rt = jiuwen::ResourceManager::RegisterTool(
        toolInfo, []() -> std::shared_ptr<jiuwen::Tool> { return nullptr; }); // 惰性创建走注册表回查
    (void)rt;
    const jiuwen::ToolInfo paramOrder = jiuwen::ToolInfo::createToolInfo(
        "demo_echo", "echo tool", {{"text", "text to echo", "string", true}});
    Check(paramOrder.parametersSchema.isRequired, "createToolInfo marks required param");
    // 回归（check.md P3）：schema 的 type 必须取类型字段，而不是描述文本。
    Check(paramOrder.parametersSchema.param.find("\"type\":\"string\"") != std::string::npos,
          "createToolInfo maps param type (not description) into schema");
    const jiuwen::ErrorCode at = agent.AddTools({"demo_wf"}); // workflow 以工具形态挂载
    Check(at == jiuwen::ErrorCode::SUCCESS, "AddTools(workflow-as-tool)");
    // 设备回归案例 2026-09-24：tvservice GetOrCreateAgent 会 AddTools 8 个工具名，
    // 其中 InteractionTool 为旧内核内置（GetInternalToolList 合成），shim 必须内置注册。
    const jiuwen::ErrorCode atBuiltin = agent.AddTools({"InteractionTool", "demo_echo"});
    Check(atBuiltin == jiuwen::ErrorCode::SUCCESS, "AddTools built-in InteractionTool (device case)");

    // ---- 8) RegisterModel：宿主 BaseModel 经 trampoline 实现内核模型 SPI ----
    // 全链路闭环：Agent.Invoke → Rust react 引擎 → HostModelClient →
    // ModelInvokeTrampoline → DemoHostModel::Invoke → AIMessage JSON 回内核。
    const jiuwen::ErrorCode rm = jiuwen::ResourceManager::GetInstance().RegisterModel(
        "shim_demo_host",
        [](const jiuwen::ModelConfig& cfg) -> std::unique_ptr<jiuwen::BaseModel> {
            return std::make_unique<DemoHostModel>(cfg);
        });
    Check(rm == jiuwen::ErrorCode::SUCCESS, "RegisterModel returns SUCCESS");

    auto hostAgentConfig = std::make_shared<jiuwen::AgentConfig>();
    hostAgentConfig->id = "host_model_agent";
    hostAgentConfig->name = "host_model_agent";
    hostAgentConfig->description = "shim selftest host-model agent";
    hostAgentConfig->modelConfig.conf.emplace(
        "model_provider", jiuwen::AnyValue(std::string("shim_demo_host")));
    jiuwen::Agent hostAgent(hostAgentConfig);

    auto hostRequest = std::make_shared<jiuwen::Request>();
    hostRequest->sessionId = "session-host";
    hostRequest->requestId = "request-host";
    hostRequest->query = "hello from host";
    std::string hostStreamText;
    const jiuwen::Response hostResponse = hostAgent.Invoke(
        hostRequest, jiuwen::StreamFilter{jiuwen::StreamMode::OUTPUT, {}},
        [&](const std::shared_ptr<jiuwen::StreamData>& data) {
            if (data->code == static_cast<int>(jiuwen::StreamCode::PARTIAL_CONTENT)) {
                hostStreamText += data->payload;
            }
        });
    Check(hostResponse.errorCode == jiuwen::ErrorCode::SUCCESS, "host-model agent Invoke SUCCESS");
    Check(hostResponse.status == jiuwen::TaskStatus::SUCCESS, "host-model agent task SUCCESS");
    Check(g_hostModelInvokes >= 1, "host BaseModel::Invoke actually reached");
    Check(g_hostModelLastUserQuery == "hello from host",
          "host model received the user query via content[messages]");
    Check(hostStreamText.find("host-model-ok: hello from host") != std::string::npos,
          "host model reply streamed back through the react engine");

    // ---- 9) RegisterIntent：意图配置转发 capi（一个意图一个工具） ----
    const jiuwen::ErrorCode ri = jiuwen::ResourceManager::GetInstance().RegisterIntent(
        R"([{"intentName":"demo_intent","description":"open demo page","bundleName":"com.example.demo"}])");
    Check(ri == jiuwen::ErrorCode::SUCCESS, "RegisterIntent returns SUCCESS");
    const jiuwen::ErrorCode riBad =
        jiuwen::ResourceManager::GetInstance().RegisterIntent(R"([{"description":"no name"}])");
    Check(riBad == jiuwen::ErrorCode::INVALID_PARAM, "RegisterIntent rejects missing intentName");

    // ---- 10) RegisterAgent + AddAgents：子智能体挂成委派工具 ----
    jiuwen::AgentCard subCard;
    subCard.name = "demo_sub_agent";
    subCard.description = "demo sub agent";
    const jiuwen::ErrorCode ra = jiuwen::ResourceManager::GetInstance().RegisterAgent(
        subCard, []() -> std::shared_ptr<jiuwen::Agent> { return nullptr; });
    Check(ra == jiuwen::ErrorCode::SUCCESS, "RegisterAgent returns SUCCESS");
    const jiuwen::ErrorCode aa = hostAgent.AddAgents({"demo_sub_agent"});
    Check(aa == jiuwen::ErrorCode::SUCCESS, "AddAgents attaches registered agent (delegate tool)");
    const jiuwen::ErrorCode aaBad = hostAgent.AddAgents({"missing_agent"});
    Check(aaBad == jiuwen::ErrorCode::GET_AGENT_INFO_FAILED,
          "AddAgents rejects unregistered agent (legacy GET_AGENT_INFO_FAILED)");

    // ---- 11) PromptHook 注册表 ----
    jiuwen::RegisterPromptHook(std::make_shared<DemoHook>());
    Check(jiuwen::GetPromptHooks().size() == 1, "RegisterPromptHook / GetPromptHooks");
    jiuwen::ClearPromptHooks();
    Check(jiuwen::GetPromptHooks().empty(), "ClearPromptHooks");

    // ---- 9) Trace：BeginTrace/EndTrace/导出 ----
    {
        auto trace = common::TaskTraceManager::Instance().BeginTrace<DemoTrace>(
            "task-1", "trace-1", "");
        trace->output = "done";
        common::TaskTraceManager::Instance().EndTrace("task-1", "trace-1");
        const std::vector<common::SpanView> views =
            common::TaskTraceManager::Instance().GetTaskTracesAsSpanViews("task-1");
        Check(views.size() == 1 && views[0].stepId == "trace-1", "trace begin/end/export as SpanView");
        size_t taskCount = 0;
        size_t traceCount = 0;
        const auto ids = common::TaskTraceManager::Instance().ListTaskIds(taskCount, traceCount);
        Check(!ids.empty() && taskCount >= 1 && traceCount >= 1, "ListTaskIds");
        common::TaskTraceManager::Instance().ClearTask("task-1");
        Check(common::TaskTraceManager::Instance().GetTaskTracesAsSpanViews("task-1").empty(),
              "ClearTask");
    }

    std::fprintf(stdout, "=== %s (failures=%d) ===\n", g_failures == 0 ? "RESULT: PASS" : "RESULT: FAIL",
                 g_failures);
    return g_failures == 0 ? 0 : 1;
}
