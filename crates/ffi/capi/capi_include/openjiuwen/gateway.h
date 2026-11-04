#ifndef OPENJIUWEN_GATEWAY_H
#define OPENJIUWEN_GATEWAY_H
#include "openjiuwen.h"
#ifdef __cplusplus
extern "C" {
#endif
/* Optional features: gateway, gateway-wechat, gateway-sqlite. Existing ABI unchanged. */
typedef struct OpenJiuwenGateway openjiuwen_gateway;
typedef struct OpenJiuwenGatewayOperation openjiuwen_gateway_operation;
#define OPENJIUWEN_GATEWAY_CONFLICT (-20)
#define OPENJIUWEN_GATEWAY_DENIED (-21)
#define OPENJIUWEN_GATEWAY_STORAGE (-22)
#define OPENJIUWEN_GATEWAY_SERVICE (-23)
/* Thread-safe callbacks. No exception or reentry into gateway APIs allowed.
   Views expire on return. authorize must return promptly; invoke_tool runs on
   a blocking worker and must bound its own duration. destroy runs after the
   last callback, possibly after gateway_free if shutdown timed out.
   userdata ownership transfers ONLY on successful create. */
typedef struct openjiuwen_gateway_callbacks {
    uint32_t struct_size;
    void *userdata;
    int32_t (*authorize)(void *, openjiuwen_json_view request);
    int32_t (*invoke_tool)(void *, openjiuwen_json_view context, openjiuwen_json_view args,
                           openjiuwen_owned_json *output, openjiuwen_error *error);
    openjiuwen_userdata_destroy_fn destroy;
} openjiuwen_gateway_callbacks;
/* Same control thread, serialized calls. Initialize output/error to zero.
   Reuse openjiuwen_owned_json_free / openjiuwen_error_free for returned data. */
OPENJIUWEN_API int32_t openjiuwen_gateway_create(openjiuwen_runtime *, openjiuwen_json_view,
    const openjiuwen_gateway_callbacks *, openjiuwen_gateway **, openjiuwen_error *);
OPENJIUWEN_API int32_t openjiuwen_gateway_command(openjiuwen_gateway *, openjiuwen_json_view,
    openjiuwen_owned_json *, openjiuwen_error *);
OPENJIUWEN_API int32_t openjiuwen_gateway_start(openjiuwen_gateway *, openjiuwen_error *);
OPENJIUWEN_API int32_t openjiuwen_gateway_shutdown(openjiuwen_gateway *, uint64_t grace_ms, openjiuwen_error *);
OPENJIUWEN_API void openjiuwen_gateway_free(openjiuwen_gateway *);
/* gateway-wechat: begin {"kind":"login"|"pair"}; poll snapshots include
   waiting_scan/qr_content or waiting_pair/pairing_code then a terminal state. */
OPENJIUWEN_API int32_t openjiuwen_gateway_wechat_begin(openjiuwen_gateway *, openjiuwen_json_view,
    openjiuwen_gateway_operation **, openjiuwen_error *);
OPENJIUWEN_API int32_t openjiuwen_gateway_operation_poll(openjiuwen_gateway_operation *, openjiuwen_owned_json *, openjiuwen_error *);
OPENJIUWEN_API void openjiuwen_gateway_operation_cancel(openjiuwen_gateway_operation *);
OPENJIUWEN_API void openjiuwen_gateway_operation_free(openjiuwen_gateway_operation *);
#ifdef __cplusplus
}
#endif
#endif
