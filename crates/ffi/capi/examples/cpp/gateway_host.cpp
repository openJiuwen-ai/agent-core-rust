// Interactive C++ embedding example. No transport credential is printed.
#include "openjiuwen/GatewayHost.hpp"
#include <nlohmann/json.hpp>
#include <chrono>
#include <csignal>
#include <fstream>
#include <iostream>
#include <thread>
namespace {
volatile std::sig_atomic_t stopped=0;
void Stop(int){stopped=1;}
int Authorize(void* userdata,openjiuwen_json_view request) {
    try {
        auto v=nlohmann::json::parse(request.data,request.data+request.size);
        const auto& binding=v.at("action")=="binding" ? v.at("binding") : v.at("context").at("binding");
        return binding.at("owner")==*static_cast<std::string*>(userdata) ? 0 : -1;
    } catch(...) {return -1;}
}
int Setup(jiuwen::GatewayHost& host,const std::string& kind,const std::string& root) {
    int rc=host.WechatBegin(kind);if(rc)return rc;
    bool displayed=false;
    while(!stopped) {
        std::string text;rc=host.WechatPoll(text);if(rc)break;
        auto value=nlohmann::json::parse(text);auto state=value.at("state").get<std::string>();
        if(state=="waiting_scan" && !displayed) {
            std::ofstream(root+"/login-qr.svg")<<value.at("qr_svg").get<std::string>();
            std::cout<<"Open "<<root<<"/login-qr.svg and scan in WeChat.\n";displayed=true;
        }
        if(state=="waiting_pair" && !displayed) {std::cout<<"Send this text in the bot private chat: "<<value.at("pairing_code").get<std::string>()<<std::endl;displayed=true;}
        if(state=="completed") {std::cout<<"Setup completed.\n";break;}
        if(state=="failed" || state=="cancelled") {std::cerr<<value.value("error","setup failed")<<std::endl;rc=-1;break;}
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
    }
    host.WechatCancel();
    if(kind=="login")std::remove((root+"/login-qr.svg").c_str());
    return rc;
}
}
int main(int argc,char** argv) {
    if(argc!=2){std::cerr<<"usage: gateway_host CONFIG_JSON (private file)\n";return 2;}
    std::signal(SIGINT,Stop);
    try {
        std::ifstream input(argv[1]);nlohmann::json config;input>>config;
        std::string owner=config.at("owner"),root=config.at("root");
        // No callback tools in this example; the native six schedule tools are registered automatically.
        jiuwen::GatewayHost host;
        openjiuwen_gateway_callbacks cb{sizeof(cb),&owner,Authorize,nullptr,nullptr};
        int rc=host.Create(config.dump(),cb);if(rc){std::cerr<<host.LastError()<<std::endl;return 1;}
        std::cout<<"Commands: login, pair, start, stop, or management JSON. Ctrl+C then Enter to exit.\n";
        std::string line;
        while(!stopped && std::getline(std::cin,line)) {
            std::string result;
            if(line=="login" || line=="pair")rc=Setup(host,line,root);
            else if(line=="start")rc=host.Start();
            else if(line=="stop")rc=host.Shutdown();
            else {rc=host.Command(line,result);if(!result.empty())std::cout<<result<<std::endl;}
            if(rc)std::cerr<<"status="<<rc<<" "<<host.LastError()<<std::endl;
        }
        return host.Shutdown()?1:0;
    }catch(const std::exception& e){std::cerr<<e.what()<<std::endl;return 1;}
}
