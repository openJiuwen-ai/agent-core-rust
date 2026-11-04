#pragma once
#include <string>
#include "gateway.h"
namespace jiuwen {
#if defined(_WIN32)
#if defined(JIUWEN_SHIM_BUILD)
#define OPENJIUWEN_GATEWAY_CPP_API __declspec(dllexport)
#else
#define OPENJIUWEN_GATEWAY_CPP_API __declspec(dllimport)
#endif
#else
#define OPENJIUWEN_GATEWAY_CPP_API __attribute__((visibility("default")))
#endif
// Gateway 扩展不改变旧 Agent/AgentConfig ABI；所有方法由 Host 控制线程串行调用。
class OPENJIUWEN_GATEWAY_CPP_API GatewayHost final {
public:
    GatewayHost();
    ~GatewayHost();
    GatewayHost(const GatewayHost&) = delete;
    GatewayHost& operator=(const GatewayHost&) = delete;
    int Create(const std::string& config, const openjiuwen_gateway_callbacks& callbacks);
    int Command(const std::string& request, std::string& result);
    int Start();
    int Shutdown(uint64_t graceMs = 5000);
    int WechatBegin(const std::string& kind);
    int WechatPoll(std::string& result);
    void WechatCancel();
    const std::string& LastError() const;
    // 为工具回调分配 Rust 拥有的 JSON；不要传入 new/malloc 分配的 buffer。
    static int JsonOutput(const std::string& value, openjiuwen_owned_json* output, openjiuwen_error* error);
private:
    int Finish(int status, openjiuwen_error& error);
    openjiuwen_runtime* runtime_ = nullptr;
    openjiuwen_gateway* gateway_ = nullptr;
    openjiuwen_gateway_operation* operation_ = nullptr;
    std::string error_;
};
#undef OPENJIUWEN_GATEWAY_CPP_API
}
