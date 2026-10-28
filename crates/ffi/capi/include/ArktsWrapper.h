/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2012-2025. All rights reserved.
 */

#ifndef JIUWEN_LITE_OHADAPTER_H
#define JIUWEN_LITE_OHADAPTER_H

#if defined(PLATFORM_CODE) && PLATFORM_CODE == 1
#include <string>
#include <memory>
#include <map>
#include <mutex>
#include <condition_variable>

#include "napi/native_api.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {
// arkts 回调函数调用相关变量
struct CallbackContext {
public:
    CallbackContext() : CallbackContext(nullptr, nullptr) {
    }
    CallbackContext(napi_env _env, napi_ref _callbackRef) : env(_env), callbackRef(_callbackRef) {
    }
    // 释放持有的 NAPI 资源，必须在 ArkTS 主线程上调用
    void destroy()
    {
        if (tsFn) {
            napi_release_threadsafe_function(tsFn, napi_tsfn_abort);
            tsFn = nullptr;
        }
        if (callbackRef && env) {
            napi_delete_reference(env, callbackRef);
            callbackRef = nullptr;
        }
    }
    napi_env env = nullptr; // Node-API 环境
    napi_ref callbackRef = nullptr; // arkts 回调函数的引用
    napi_threadsafe_function tsFn = nullptr; // 线程安全函数
    std::string input;
    std::string output;
    std::mutex funcMtx; // 保护函数执行
    std::mutex dataMtx; // 保护数据获取
    std::condition_variable dataCV;
    bool isDataReady = false; // 标志位，表示操作是否完成
};

// 控制 arkts 调用
class SET_VISIBLE ArktsWrapper {
public:
    static napi_value registerArkts(napi_env env, napi_callback_info info);
    ArktsWrapper() = default;
    std::string invoke(const std::string& key, const std::string& parameter);
private:
    inline static std::map<std::string, std::shared_ptr<CallbackContext>> oHCallbackContextMap;
    static void asyncTaskCallback(napi_env env, napi_value js_callBack, void *context, void *data);
    void runAsyncTask();
    void asyncTask();
    std::string output;
    std::shared_ptr<CallbackContext> callbackContextPtr;
};
}

#else
#endif // defined(PLATFORM_CODE) && PLATFORM_CODE == 1

#endif // JIUWEN_LITE_OHADAPTER_H
