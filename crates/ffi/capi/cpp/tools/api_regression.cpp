// Public legacy headers only: regressions must exercise the delivered library.
#include "ResourceManager.h"
#include "PromptHook.h"
#include <nlohmann/json.hpp>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <filesystem>
#include <fstream>
#include <future>
#include <iostream>
#include <mutex>
#include <thread>

using namespace jiuwen;
using Json = nlohmann::json;
namespace {
int failures = 0;
void Check(bool ok, const char* name) {
    std::cout << (ok ? "PASS " : "FAIL ") << name << std::endl;
    if (!ok) ++failures;
}
std::string Text(const ComponentIOInfos& input, const std::string& key) {
    auto it = input.find(key);
    return it == input.end() ? "" : it->second.get<std::string>().value_or("");
}
struct Observations {
    ModelConfig config;
    std::vector<std::shared_ptr<BaseMessage>> messages;
    std::vector<std::string> tools;
} observed;
struct Model final : BaseModel {
    explicit Model(const ModelConfig& config) : BaseModel(config) { observed.config = config; }
    std::shared_ptr<AIMessage> Invoke(const std::map<std::string, AnyValue>& input,
        const std::function<void(const std::string&, int, StreamCode)>& emit) override {
        observed.messages = input.at("messages").get<std::vector<std::shared_ptr<BaseMessage>>>().value();
        observed.tools.clear();
        auto tools = input.find("tools");
        if (tools != input.end()) {
            auto list = tools->second.get<VectorToolInfo>().value();
            for (const auto& t : list) observed.tools.push_back(t.name);
        }
        std::string tool;
        auto it = modelConfig_.find("test_tool");
        if (it != modelConfig_.end()) tool = it->second.get<std::string>().value_or("");
        auto result = std::make_shared<AIMessage>();
        bool hasResult = false;
        for (const auto& message : observed.messages) if (message->role == "tool") {
            hasResult = true;
            result->content = message->content;
        }
        if (!tool.empty() && !hasResult) {
            ToolCall call;
            call.id = "call-regression"; call.type = "function";
            call.function = {tool, "{}"};
            result->toolCalls.push_back(call);
        } else if (!hasResult) {
            result->content = "onetwo";
            if (emit) { emit("one", 0, StreamCode::PARTIAL_CONTENT); emit("two", 1, StreamCode::PARTIAL_CONTENT); }
        }
        return result;
    }
};
bool HasTool(const std::string& name) { return std::find(observed.tools.begin(), observed.tools.end(), name) != observed.tools.end(); }
bool HasMessage(const std::string& content) {
    for (const auto& message : observed.messages) if (message->content == content) return true;
    return false;
}
size_t UserCount() { size_t n=0; for (const auto& m : observed.messages) if (m->role=="user") ++n; return n; }
struct Hook final : PromptHook {
    std::string requestId;
    LlmMessageList BuildExtraMessages(const std::string& id) override {
        requestId = id;
        return {std::make_shared<SystemMessage>("dynamic-hook")};
    }
};
std::shared_ptr<AgentConfig> Config(const std::string& id) {
    auto config = std::make_shared<AgentConfig>();
    config->id = id; config->name = id; config->version = "v1";
    config->modelConfig.conf["model_provider"] = AnyValue(std::string("reg.model"));
    config->modelConfig.conf["model"] = AnyValue(std::string("test"));
    config->modelConfig.conf["temperature"] = AnyValue(0.25);
    config->modelConfig.conf["custom"] = AnyValue(std::string("keep"));
    config->modelConfig.apiKey = "Bearer host-owned";
    config->modelConfig.apiBase = "host://exact/path/chat/completions";
    config->modelConfig.formatType = FormatType::GLM;
    config->promptTemplates["system"] = "configured-prompt";
    return config;
}
Response Invoke(Agent& agent, const std::string& session, const std::string& query,
                const std::function<void(const std::shared_ptr<StreamData>&)>& callback = {}) {
    auto request = std::make_shared<Request>();
    request->sessionId = session; request->requestId = session + "-request"; request->query = query;
    return agent.Invoke(request, {StreamMode::OUTPUT, {}}, callback);
}
std::atomic<int> cancelled{0}, attempts{0}, timedOut{0}, received{0};
struct Echo final : Component {
    using Component::Component;
    ComponentResult Run(const ComponentIOInfos& input, const std::shared_ptr<RuntimeContext>& context) override {
        ComponentResult r; r.componentOutput = input;
        r.componentOutput["workflow"] = AnyValue(context->workflowConfig.id);
        return r;
    }
};
struct Ask final : Component {
    using Component::Component;
    void NotifyCancel() override { ++cancelled; }
    ComponentResult Run(const ComponentIOInfos&, const std::shared_ptr<RuntimeContext>& context) override {
        auto reply = WaitForUserInput(context, "question", UserInputType::TEXT, 2000);
        return {0, "", {{"reply", AnyValue(reply.userInput)}, {"kind", AnyValue(int32_t(reply.responseType))}}};
    }
};
struct Retry final : Component {
    using Component::Component;
    ComponentResult Run(const ComponentIOInfos&, const std::shared_ptr<RuntimeContext>&) override {
        ++attempts; throw std::runtime_error("expected failure");
    }
};
struct Timeout final : Component {
    using Component::Component;
    std::mutex mutex; std::condition_variable cv; bool stopped=false;
    void NotifyTimeout(int) override { { std::lock_guard<std::mutex> lock(mutex); stopped=true; } ++timedOut; cv.notify_one(); }
    ComponentResult Run(const ComponentIOInfos&, const std::shared_ptr<RuntimeContext>&) override {
        std::unique_lock<std::mutex> lock(mutex); cv.wait_for(lock,std::chrono::seconds(2),[&]{return stopped;});
        return {};
    }
};
struct Emit final : Component {
    using Component::Component;
    ComponentResult Run(const ComponentIOInfos&, const std::shared_ptr<RuntimeContext>& context) override {
        // Public context must carry stream identity into a joined host worker.
        std::thread worker([&] {
            auto event=std::make_shared<StreamData>(); event->modes={StreamMode::CUSTOM}; event->payload="custom-data";
            StreamOutput(event,context);
        });
        worker.join(); return {};
    }
};
struct Receive final : Component {
    using Component::Component;
    bool GetStreamFilter(StreamFilter& filter) override { filter={StreamMode::CUSTOM,{{"componentId",{"emit"}}}}; return true; }
    void ProcessStreamInput(const std::shared_ptr<StreamData>& data, const std::shared_ptr<RuntimeContext>&) override {
        if (data->payload=="custom-data") ++received;
    }
};
std::atomic<int> nestedTyped{0}, nestedResolved{0};
struct Nested final : Component {
    using Component::Component;
    ComponentResult Run(const ComponentIOInfos& input, const std::shared_ptr<RuntimeContext>&) override {
        ComponentResult r;
        // 嵌套引用回归：容器内的 ${...} 必须被解析（而非原样透传引用字符串），
        // 且含引用容器按原版 ProcessMap/ProcessVector 口径重建为
        // StringUnorderedMap / VectorAnyValue（字面量叶子原样存活）。
        if (auto map = input.at("value").get<StringUnorderedMap>()) {
            ++nestedTyped;
            if (map->at("id").get<std::string>().value_or("") == "mapped" &&
                map->at("literal").get<std::string>().value_or("") == "keep" &&
                map->at("count").get<int64_t>().value_or(0) == 7) {
                ++nestedResolved;
            }
            if (auto items = map->at("tags").get<VectorAnyValue>()) {
                if (items->size() == 2 && (*items)[0].get<std::string>().value_or("") == "mapped" &&
                    (*items)[1].get<std::string>().value_or("") == "fixed") ++nestedResolved;
            }
        }
        r.componentOutput = input;
        return r;
    }
};
void Register(const std::string& id, std::function<std::shared_ptr<Workflow>()> creator) {
    if (ResourceManager::GetInstance().RegisterWorkflow(ToolInfo::createToolInfo(id,id,{}),creator)!=ErrorCode::SUCCESS)
        throw std::runtime_error("register workflow " + id);
}
std::shared_ptr<Workflow> Single(const std::string& id, const std::string& type,
                               const ExceptionHandleConfig& policy = {}) {
    auto workflow=std::make_shared<Workflow>(WorkflowConfig{id,id,"v1","regression"});
    ComponentConfig config; config.id="leaf"; config.name="leaf"; config.type=type;
    config.inputs["value"]=AnyValue(std::string("${user.inputs.value}"));
    config.configs.exceptionConfig=policy;
    if (!workflow->AddComponent(config)) throw std::runtime_error("add component");
    return workflow;
}
std::shared_ptr<WorkflowRequest> RequestFor(const std::string& workflow, const std::string& session="workflow-session") {
    auto q=std::make_shared<WorkflowRequest>(); q->sessionId=session; q->requestId=session+"-request";
    q->workflowId=workflow; q->workflowVersion="v1"; return q;
}
struct DB final : BaseDB {
    std::vector<std::pair<std::string,std::vector<DBCondition>>> deletions;
    bool fail=false; int inits=0;
    bool Init(const DBConfig&) override { ++inits; return true; }
    bool CreateTable(const DBTableSchema&) override { return true; }
    bool Add(const std::string&,const DBRecords&) override { return true; }
    bool Update(const std::string&,const std::vector<DBCondition>&,const DBRecord&) override { return true; }
    bool Delete(const std::string& table,const std::vector<DBCondition>& where) override { deletions.emplace_back(table,where); return !fail; }
    DBRecords Query(const QueryParams&) override { return {}; }
};
}

int main() {
try {
    auto& resources=ResourceManager::GetInstance();
    resources.RegisterModel("reg.model",[](const auto& cfg){return std::make_unique<Model>(cfg);});
    resources.RegisterComponent("reg.echo","1",[](const auto& cfg){return std::make_unique<Echo>(cfg);});
    resources.RegisterComponent("reg.ask","1",[](const auto& cfg){return std::make_unique<Ask>(cfg);});
    resources.RegisterComponent("reg.retry","1",[](const auto& cfg){return std::make_unique<Retry>(cfg);});
    resources.RegisterComponent("reg.timeout","1",[](const auto& cfg){return std::make_unique<Timeout>(cfg);});
    resources.RegisterComponent("reg.emit","1",[](const auto& cfg){return std::make_unique<Emit>(cfg);});
    resources.RegisterComponent("reg.receive","1",[](const auto& cfg){return std::make_unique<Receive>(cfg);});
    resources.RegisterComponent("reg.nested","1",[](const auto& cfg){return std::make_unique<Nested>(cfg);});
    auto config=Config("reg-agent");
    auto temp=std::filesystem::temp_directory_path()/("jiuwen-api-regression-"+std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    std::filesystem::create_directories(temp/"demo");
    std::ofstream(temp/"demo"/"SKILL.md") << "---\nname: demo\ndescription: regression\n---\nbody\n";
    config->skillDirs={temp.string()};
    Agent agent(config);
    std::string deltas;
    Check(Invoke(agent,"history","first",[&](const auto& d){
        if(d->code==0) deltas+=Json::parse(d->payload).value("content",std::string());
    }).errorCode==ErrorCode::SUCCESS && deltas=="onetwo","host model streaming preserves all deltas");
    Check(observed.config.apiKey==config->modelConfig.apiKey && observed.config.apiBase==config->modelConfig.apiBase &&
          observed.config.formatType==FormatType::GLM && observed.config.conf.at("custom").get<std::string>().value()=="keep" &&
          observed.config.conf.at("temperature").get<double>().value()==0.25,"host model receives original configuration");
    Check(HasTool("skill_demo") && HasMessage("configured-prompt"),"skillDirs and configured system prompt apply");
    Check(Invoke(agent,"history","second").errorCode==ErrorCode::SUCCESS && UserCount()==2,"nullable assistant history supports second Invoke");
    auto hook=std::make_shared<Hook>(); RegisterPromptHook(hook);
    Check(Invoke(agent,"hook","third").errorCode==ErrorCode::SUCCESS && HasMessage("dynamic-hook") && hook->requestId=="hook-request","new hooks apply to existing agents with requestId");
    ClearPromptHooks();
    Check(Invoke(agent,"hook","fourth").errorCode==ErrorCode::SUCCESS && !HasMessage("dynamic-hook"),"cleared hook is absent and never persisted in history");
    Check(agent.DeleteMemory("history",MemoryType::SHORT_TERM,DeleteMemoryMode::ALL)==ErrorCode::SUCCESS &&
          Invoke(agent,"history","reset").errorCode==ErrorCode::SUCCESS && UserCount()==1,"DeleteMemory clears actual session context");
    Check(Invoke(agent,"hook","fifth").errorCode==ErrorCode::SUCCESS && UserCount()==3,"DeleteMemory preserves other sessions");
    ResourceManager::SetSkillEnabled("demo",false);
    Check(Invoke(agent,"skills-off","test").errorCode==ErrorCode::SUCCESS && !HasTool("skill_demo"),"disabling skill removes existing agent tool");
    ResourceManager::SetSkillEnabled("demo",true);
    Check(Invoke(agent,"skills-on","test").errorCode==ErrorCode::SUCCESS && HasTool("skill_demo"),"reenabling skill restores existing agent tool");

    Register("reg.ask",[]{return Single("reg.ask","reg.ask");});
    auto ask=RequestFor("reg.ask"); int submit=-1;
    auto reply=agent.InvokeWorkflow(ask,{StreamMode::OUTPUT,{}},[&](const auto& event){
        auto data=Json::parse(event->payload,nullptr,false);
        if(data.is_object() && data.value("type","")=="interaction") submit=int(Agent::SubmitUserInputResponse(data["data"]["interactionId"],UserResponseType::SUCCESS,"accepted"));
    });
    Check(reply.errorCode==ErrorCode::SUCCESS && submit==0 && Json::parse(reply.message)["reply"]=="accepted","workflow interaction submits synchronously without deadlock");
    int cancel=-1;
    reply=agent.InvokeWorkflow(ask,{StreamMode::OUTPUT,{}},[&](const auto& event){
        auto data=Json::parse(event->payload,nullptr,false);
        if(data.is_object() && data.value("type","")=="interaction") cancel=int(agent.Cancel(ask->sessionId,ask->requestId).errorCode);
    });
    Check(cancel==0 && reply.status==TaskStatus::CANCELLED && cancelled==1,"Cancel wakes workflow interaction and notifies component");
    Register("reg.child",[]{return Single("reg.child","reg.echo");});
    Register("reg.parent",[]{
        auto p=std::make_shared<Workflow>(WorkflowConfig{"reg.parent","parent","v1",""});
        ComponentConfig c; c.id="sub"; c.type="jiuwen.workflowComposite";
        c.inputs["value"]=AnyValue(std::string("${user.inputs.child}"));
        c.configs.fields["reference"]=AnyValue(StringUnorderedMap{{"id",AnyValue(std::string("reg.child"))}});
        p->AddSubWorkflow("reg.child"); p->AddComponent(c);
        c={}; c.id="after"; c.type="reg.echo";
        c.inputs["value"]=AnyValue(std::string("${sub.value}"));
        c.inputs["childWorkflow"]=AnyValue(std::string("${sub.workflow}"));
        p->AddComponent(c); p->AddConnect("sub","after"); return p;
    });
    auto nested=[&](std::string value){ auto q=RequestFor("reg.parent",value); q->inputs["child"]=AnyValue(value);
        auto r=agent.InvokeWorkflow(q,{StreamMode::OUTPUT,{}},{});
        if(r.errorCode!=ErrorCode::SUCCESS) return false;
        auto j=Json::parse(r.message); return j["value"]==value && j["childWorkflow"]=="reg.child" && j["workflow"]=="reg.parent";
    };
    auto one=std::async(std::launch::async,nested,"mapped-one"); auto two=std::async(std::launch::async,nested,"mapped-two");
    Check(one.get() && two.get(),"concurrent nested workflows isolate bindings, context and outputs");
    Register("reg.nested",[]{
        auto w=std::make_shared<Workflow>(WorkflowConfig{"reg.nested","nested","v1",""});
        ComponentConfig c; c.id="leaf"; c.name="leaf"; c.type="reg.nested";
        c.inputs["value"]=AnyValue(StringUnorderedMap{
            {"id",AnyValue(std::string("${user.inputs.value}"))},
            {"literal",AnyValue(std::string("keep"))},
            {"count",AnyValue(int32_t(7))},
            {"tags",AnyValue(VectorAnyValue{AnyValue(std::string("${user.inputs.value}")),AnyValue(std::string("fixed"))})}});
        if (!w->AddComponent(c)) throw std::runtime_error("add component"); return w; });
    auto nestedReq=RequestFor("reg.nested"); nestedReq->inputs["value"]=AnyValue(std::string("mapped"));
    reply=agent.InvokeWorkflow(nestedReq,{StreamMode::OUTPUT,{}},{});
    Check(reply.errorCode==ErrorCode::SUCCESS && nestedTyped==1 && nestedResolved==2 &&
          Json::parse(reply.message)["value"]["id"]=="mapped" &&
          Json::parse(reply.message)["value"]["tags"][0]=="mapped",
          "nested container inputs resolve references and keep typed containers");
    Register("reg.retry",[]{ExceptionHandleConfig policy; policy.retryTime=2; policy.type=ExceptionHandleType::RETURN_DEFAULT;
        policy.defaultOutputs["fallback"]=AnyValue(std::string("default")); return Single("reg.retry","reg.retry",policy);});
    reply=agent.InvokeWorkflow(RequestFor("reg.retry"),{StreamMode::OUTPUT,{}},{});
    Check(reply.errorCode==ErrorCode::SUCCESS && attempts==3 && Json::parse(reply.message)["fallback"]=="default","exceptions retry and return configured defaults");
    Register("reg.timeout",[]{ExceptionHandleConfig policy; policy.timeout=0.02; return Single("reg.timeout","reg.timeout",policy);});
    reply=agent.InvokeWorkflow(RequestFor("reg.timeout"),{StreamMode::OUTPUT,{}},{});
    Check(reply.status==TaskStatus::FAILED && timedOut==1,"component timeout notifies host and fails workflow");
    Register("reg.stream",[]{ auto w=std::make_shared<Workflow>(WorkflowConfig{"reg.stream","stream","v1",""});
        ComponentConfig c; c.id="emit"; c.type="reg.emit"; w->AddComponent(c);
        c.id="receive"; c.type="reg.receive"; w->AddComponent(c); w->AddConnect("emit","receive"); return w; });
    int events=0;
    reply=agent.InvokeWorkflow(RequestFor("reg.stream"),{StreamMode::CUSTOM,{{"componentId",{"emit"}}}},[&](const auto& e){if(e->payload=="custom-data")++events;});
    Check(reply.errorCode==ErrorCode::SUCCESS && events==1 && received==1,"worker stream reaches matching callback and component subscriber");
    events=0;
    agent.InvokeWorkflow(RequestFor("reg.stream"),{StreamMode::CUSTOM,{{"componentId",{"missing"}}}},[&](const auto&){++events;});
    Check(events==0 && received==2,"external stream filter does not suppress internal subscriptions");

    auto toolConfig=Config("workflow-tool-agent"); toolConfig->modelConfig.conf["test_tool"]=AnyValue(std::string("reg.ask"));
    Agent toolAgent(toolConfig); Check(toolAgent.AddWorkflows({"reg.ask"})==ErrorCode::SUCCESS,"workflow attaches as agent tool");
    submit=-1;
    reply=Invoke(toolAgent,"tool-session","ask",[&](const auto& event){auto data=Json::parse(event->payload,nullptr,false);
        if(data.is_object()&&data.value("type","")=="interaction") submit=int(Agent::SubmitUserInputResponse(data["data"]["interactionId"],UserResponseType::SUCCESS,"tool-accepted"));});
    Check(reply.errorCode==ErrorCode::SUCCESS && submit==0 && reply.message.find("tool-accepted")!=std::string::npos,"workflow tool has session, streaming and interaction context");
    int beforeCancel=cancelled.load(); cancel=-1;
    reply=Invoke(toolAgent,"tool-cancel","ask",[&](const auto& event){auto data=Json::parse(event->payload,nullptr,false);
        if(data.is_object()&&data.value("type","")=="interaction") cancel=int(toolAgent.Cancel("tool-cancel","tool-cancel-request").errorCode);});
    for(int i=0; i<200 && cancelled==beforeCancel; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(5));
    Check(cancel==0 && reply.status==TaskStatus::CANCELLED && cancelled>beforeCancel,"parent cancellation reaches workflow tool component");
    AgentCard childCard; childCard.name="reg.childagent";
    // Attach the child workflow when constructing the delegated agent.
    resources.RegisterAgent(childCard,[toolConfig]{auto child=std::make_shared<Agent>(toolConfig); child->AddWorkflows({"reg.ask"}); return child;});
    auto parentConfig=Config("parent-agent"); parentConfig->modelConfig.conf["test_tool"]=AnyValue(std::string("reg.childagent"));
    Agent parent(parentConfig); Check(parent.AddAgents({"reg.childagent"})==ErrorCode::SUCCESS,"subagent attaches as delegate tool");
    submit=-1;
    reply=Invoke(parent,"delegate","ask child",[&](const auto& event){auto data=Json::parse(event->payload,nullptr,false);
        if(data.is_object()&&data.value("type","")=="interaction") submit=int(Agent::SubmitUserInputResponse(data["data"]["interactionId"],UserResponseType::SUCCESS,"child-accepted"));});
    Check(reply.errorCode==ErrorCode::SUCCESS && submit==0 && reply.message.find("child-accepted")!=std::string::npos,"subagent workflow interaction forwards and routes response");
    auto db=std::make_shared<DB>();
    Check(resources.RegisterDB("",{})==ErrorCode::INVALID_PARAM,"RegisterDB rejects invalid registration");
    Check(resources.RegisterDB("reg.db",[db](const DBConfig&){return db;})==ErrorCode::SUCCESS,"RegisterDB retains host factory");
    auto dbConfig=Config("db-agent");
    for(auto type:{DBType::RDB,DBType::VDB}) { DBConfig c; c.dbProvider="reg.db"; c.dbType=type; dbConfig->contextEngineConfig.dbConfigs[type]=c; }
    Agent dbAgent(dbConfig);
    Check(dbAgent.DeleteMemory("conversation",MemoryType::LONG_TERM,DeleteMemoryMode::ALL)==ErrorCode::SUCCESS &&
          db->inits==2 && db->deletions.size()==3 && db->deletions[0].first=="embeddings" &&
          db->deletions[0].second.size()==3 && std::get<std::string>(db->deletions[0].second[2].value)=="conversation",
          "long-term deletion uses host DB and legacy table/condition scopes");
    db->fail=true;
    Check(dbAgent.DeleteMemory("conversation",MemoryType::LONG_TERM,DeleteMemoryMode::ALL)==ErrorCode::DELETE_MEMORY_FAILED,"DB deletion failure is propagated");
    Check(agent.DeleteMemory("",MemoryType::SHORT_TERM,DeleteMemoryMode::ALL)==ErrorCode::INVALID_PARAM,"DeleteMemory validates session");
    Component component(ComponentConfig{});
    Check(component.RemoteExecute({},"test",std::make_shared<RuntimeContext>(),{}).code==0 &&
          component.RemoteExecute({},"test",nullptr,{}).code==-1,"RemoteExecute preserves original empty success and null-context error");
    Check(ResourceManager::RegisterMCPServer(R"({"toolServers":{"x":{"url":"http://localhost:1","timeout":"bad"}}})")!=ErrorCode::SUCCESS,"MCP rejects malformed timeout without throwing");
    std::filesystem::remove(temp/"demo"/"SKILL.md"); std::filesystem::remove(temp/"demo"); std::filesystem::remove(temp);
} catch(const std::exception& ex) { std::cerr << "unexpected exception: " << ex.what() << std::endl; ++failures; }
    std::cout << "failures=" << failures << std::endl;
    return failures==0 ? 0 : 1;
}
