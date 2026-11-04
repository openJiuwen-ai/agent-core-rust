#include "openjiuwen/GatewayHost.hpp"
namespace {
openjiuwen_json_view View(const std::string& s) { return {reinterpret_cast<const uint8_t*>(s.data()), s.size()}; }
void Take(openjiuwen_owned_json& data, std::string& s) {
    s.assign(data.data ? reinterpret_cast<const char*>(data.data) : "", data.size);
    openjiuwen_owned_json_free(&data);
}
}
namespace jiuwen {
GatewayHost::GatewayHost() = default;
GatewayHost::~GatewayHost() {
    if (operation_) openjiuwen_gateway_operation_free(operation_);
    Shutdown();
    if (gateway_) openjiuwen_gateway_free(gateway_);
    if (runtime_) openjiuwen_runtime_free(runtime_);
}
int GatewayHost::Finish(int rc, openjiuwen_error& e) {
    error_.assign(e.message.data ? reinterpret_cast<const char*>(e.message.data) : "", e.message.size);
    openjiuwen_error_free(&e); return rc;
}
int GatewayHost::Create(const std::string& config, const openjiuwen_gateway_callbacks& cb) {
    if (gateway_) {error_="already configured"; return OPENJIUWEN_GATEWAY_CONFLICT;}
    openjiuwen_error e{};
    if (!runtime_) {
        openjiuwen_runtime_options opts{sizeof(opts), 2};
        int rc = openjiuwen_runtime_new(&opts, &runtime_, &e);
        if (rc) return Finish(rc, e);
    }
    return Finish(openjiuwen_gateway_create(runtime_, View(config), &cb, &gateway_, &e), e);
}
int GatewayHost::Command(const std::string& request, std::string& result) {
    openjiuwen_error e{}; openjiuwen_owned_json out{};
    int rc=openjiuwen_gateway_command(gateway_, View(request), &out, &e); Take(out,result);return Finish(rc,e);
}
int GatewayHost::Start() {openjiuwen_error e{};return Finish(openjiuwen_gateway_start(gateway_,&e),e);}
int GatewayHost::Shutdown(uint64_t ms) {
    if (!gateway_) return 0;
    openjiuwen_error e{};return Finish(openjiuwen_gateway_shutdown(gateway_,ms,&e),e);
}
int GatewayHost::WechatBegin(const std::string& kind) {
    if (kind!="login" && kind!="pair") {error_="kind must be login or pair";return -1;}
    if (operation_) {error_="poll terminal operation then cancel to release before begin";return -20;}
    openjiuwen_error e{};
    return Finish(openjiuwen_gateway_wechat_begin(gateway_,View("{\"kind\":\""+kind+"\"}"),&operation_,&e),e);
}
int GatewayHost::WechatPoll(std::string& result) {
    openjiuwen_error e{};openjiuwen_owned_json out{};
    int rc=openjiuwen_gateway_operation_poll(operation_,&out,&e);Take(out,result);return Finish(rc,e);
}
void GatewayHost::WechatCancel() {if(operation_){openjiuwen_gateway_operation_free(operation_);operation_=nullptr;}}
const std::string& GatewayHost::LastError() const {return error_;}
int GatewayHost::JsonOutput(const std::string& value, openjiuwen_owned_json* output, openjiuwen_error* error) {
    return openjiuwen_owned_json_clone(View(value),output,error);
}
}
