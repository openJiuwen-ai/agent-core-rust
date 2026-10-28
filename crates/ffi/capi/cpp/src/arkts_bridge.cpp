/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * ArktsWrapper 真实现（原版 os_adapters/harmonyos/ArktsWrapper.cpp 移植）：
 * ArkTS 侧经 NAPI 调 registerArkts 登记回调（key 数组 + callback 数组），
 * C++ 侧 invoke(key, parameter) 通过 napi_threadsafe_function 把请求投递回
 * ArkTS 线程并同步等待结果（对齐原版交互时序）。
 * 仅 PLATFORM_CODE==1（OHOS + napi 头可用）时产出符号；宿主构建
 * （Windows/CI）本 TU 编译为空——对外头文件不动。
 */
#include "shim_detail.h"

#if defined(PLATFORM_CODE) && PLATFORM_CODE == 1

#include <thread>

namespace jiuwen {

napi_valuetype checkValueType(napi_env env, napi_value& value)
{
    napi_valuetype valueType;
    napi_typeof(env, value, &valueType);
    return valueType;
}

void toNapiValue(napi_env& env, int32_t value, napi_value& result)
{
    napi_create_int32(env, value, &result);
}

void toNapiValue(napi_env env, double value, napi_value& result)
{
    napi_create_double(env, value, &result);
}

void toNapiValue(napi_env env, const std::string& value, napi_value& result)
{
    napi_create_string_utf8(env, value.c_str(), value.length(), &result);
}

void toNapiValue(napi_env env, bool value, napi_value& result)
{
    napi_get_boolean(env, value, &result);
}

void toNapiValue(napi_env env, const std::vector<double>& value, napi_value& result)
{
    napi_create_array_with_length(env, value.size(), &result);
    for (size_t i = 0; i < value.size(); i++) {
        napi_value element;
        napi_create_double(env, value[i], &element);
        napi_set_element(env, result, i, element);
    }
}

void toNapiValue(napi_env env, const std::vector<std::string>& value, napi_value& result)
{
    napi_create_array_with_length(env, value.size(), &result);
    for (size_t i = 0; i < value.size(); i++) {
        napi_value element;
        napi_create_string_utf8(env, value[i].c_str(), value[i].length(), &element);
        napi_set_element(env, result, i, element);
    }
}

bool fromNapiValue(napi_env env, napi_value value, int32_t& result)
{
    if (checkValueType(env, value) != napi_number) {
        return false;
    }
    napi_get_value_int32(env, value, &result);
    return true;
}

bool fromNapiValue(napi_env env, napi_value value, double& result)
{
    if (checkValueType(env, value) != napi_number) {
        return false;
    }
    napi_get_value_double(env, value, &result);
    return true;
}

bool fromNapiValue(napi_env env, napi_value value, std::string& result)
{
    if (checkValueType(env, value) != napi_string) {
        return false;
    }
    size_t len = 0;
    napi_get_value_string_utf8(env, value, nullptr, 0, &len);
    std::vector<char> buf(len + 1);
    napi_get_value_string_utf8(env, value, buf.data(), len + 1, &len);
    result.assign(buf.data(), len);
    return true;
}

bool fromNapiValue(napi_env env, napi_value value, bool& result)
{
    if (checkValueType(env, value) != napi_boolean) {
        return false;
    }
    napi_get_value_bool(env, value, &result);
    return true;
}

bool fromNapiValue(napi_env env, napi_value value, std::vector<double>& result)
{
    bool isArray = false;
    napi_is_array(env, value, &isArray);
    if (!isArray) {
        return false;
    }
    uint32_t arrayLength = 0;
    napi_get_array_length(env, value, &arrayLength);
    for (uint32_t i = 0; i < arrayLength; i++) {
        napi_value element;
        napi_get_element(env, value, i, &element);
        double num;
        if (fromNapiValue(env, element, num)) {
            result.push_back(num);
        } else {
            return false;
        }
    }
    return true;
}

bool fromNapiValue(napi_env env, napi_value value, std::vector<std::string>& result)
{
    bool isArray = false;
    napi_is_array(env, value, &isArray);
    if (!isArray) {
        return false;
    }
    uint32_t arrayLength = 0;
    napi_get_array_length(env, value, &arrayLength);
    for (uint32_t i = 0; i < arrayLength; i++) {
        napi_value element;
        napi_get_element(env, value, i, &element);
        std::string str;
        if (fromNapiValue(env, element, str)) {
            result.push_back(str);
        } else {
            return false;
        }
    }
    return true;
}

bool fromNapiValue(napi_env env, napi_value value, napi_ref& result)
{
    if (checkValueType(env, value) != napi_function) {
        return false;
    }
    napi_create_reference(env, value, 1, &result);
    return true;
}

bool fromNapiValue(napi_env env, napi_value value, std::vector<napi_ref>& result)
{
    bool isArray = false;
    napi_is_array(env, value, &isArray);
    if (!isArray) {
        return false;
    }
    uint32_t arrayLength = 0;
    napi_get_array_length(env, value, &arrayLength);
    for (uint32_t i = 0; i < arrayLength; i++) {
        napi_value element = nullptr;
        napi_get_element(env, value, i, &element);
        napi_ref ref;
        if (fromNapiValue(env, element, ref)) {
            result.push_back(ref);
        } else {
            return false;
        }
    }
    return true;
}

bool getObjectNamedProperty(napi_env env, napi_value object, const std::string& key, napi_value& result)
{
    if (checkValueType(env, object) != napi_object) {
        return false;
    }
    napi_status status = napi_get_named_property(env, object, key.c_str(), &result);
    return status == napi_ok;
}

static void notifyReady(CallbackContext* ptr)
{
    std::lock_guard<std::mutex> lock(ptr->dataMtx);
    ptr->isDataReady = true;
    ptr->dataCV.notify_one();
}

static napi_value promiseSettledCallback(napi_env env, napi_callback_info info)
{
    size_t argc = 1;
    napi_value argv[1] = {nullptr};
    void* param_in = nullptr;
    napi_get_cb_info(env, info, &argc, argv, nullptr, &param_in);
    if (!param_in) {
        shim::DeviceLog(6, "[jiuwen-arkts] no data provided to settled callback");
    }
    auto ptr = static_cast<CallbackContext*>(param_in);
    std::string retValue;
    fromNapiValue(env, argv[0], retValue);
    ptr->output = retValue;
    notifyReady(ptr);
    return nullptr;
}

std::string ArktsWrapper::invoke(const std::string& key, const std::string& parameter)
{
    auto iter = oHCallbackContextMap.find(key);
    if (iter == oHCallbackContextMap.end()) {
        return "";
    }
    callbackContextPtr = oHCallbackContextMap[key];
    // 开启锁保护，确保只有一个线程执行 runAsyncTask 函数
    std::lock_guard<std::mutex> funcLock(callbackContextPtr->funcMtx);
    callbackContextPtr->input = parameter;

    runAsyncTask();

    return output;
}

void ArktsWrapper::runAsyncTask()
{
    // 启动 C++ 子线程
    std::thread t(&ArktsWrapper::asyncTask, this);
    t.join(); // 必须等待结束

    // 释放线程安全函数 tsFn
    napi_release_threadsafe_function(callbackContextPtr->tsFn, napi_tsfn_release);

    shim::DeviceLog(4, "[jiuwen-arkts] the child thread has finished; now proceed to the next step");
}

void ArktsWrapper::asyncTask()
{
    if (callbackContextPtr->env == nullptr || callbackContextPtr->callbackRef == nullptr) {
        shim::DeviceLog(6, "[jiuwen-arkts] callbackContextPtr is nullptr");
        return;
    }
    // 获取线程安全函数的使用权
    napi_acquire_threadsafe_function(callbackContextPtr->tsFn);
    // 请求调用 ArkTS 回调（非阻塞式）
    napi_status status = napi_call_threadsafe_function(callbackContextPtr->tsFn,
                                                       callbackContextPtr.get(),
                                                       napi_tsfn_nonblocking);
    if (status != napi_ok) {
        shim::DeviceLog(6, "[jiuwen-arkts] threadsafe function queue is full");
        return;
    }

    // 等待回调函数 asyncTaskCallback 执行完毕
    std::unique_lock<std::mutex> dataLock(callbackContextPtr->dataMtx);
    callbackContextPtr->dataCV.wait(dataLock, [this] { return callbackContextPtr->isDataReady; });
    // 复制到成员变量中
    output = callbackContextPtr->output;
    // 置位
    callbackContextPtr->isDataReady = false;
    shim::DeviceLog(4, "[jiuwen-arkts] ThreadSafeCallJs finished, resuming sub thread");
}

void ArktsWrapper::asyncTaskCallback(napi_env env, napi_value js_callBack, void *context, void *data)
{
    auto ptr = static_cast<CallbackContext*>(data);
    if (ptr == nullptr) {
        return;
    }
    napi_get_reference_value(env, ptr->callbackRef, &js_callBack);

    napi_valuetype valueType = napi_undefined;
    napi_typeof(env, js_callBack, &valueType);
    if (valueType != napi_valuetype::napi_function) {
        notifyReady(ptr);
        return;
    }

    napi_value argv[1];
    toNapiValue(env, ptr->input, argv[0]);
    size_t argc = sizeof(argv) / sizeof(argv[0]);
    napi_value promiseObj = nullptr;
    napi_call_function(env, nullptr, js_callBack, argc, argv, &promiseObj);

    bool isPromise = false;
    napi_is_promise(env, promiseObj, &isPromise);
    if (!isPromise) {
        std::string retValue;
        fromNapiValue(env, promiseObj, retValue);
        ptr->output = retValue;
        notifyReady(ptr);
        return;
    }

    napi_value promiseThen = nullptr;
    getObjectNamedProperty(env, promiseObj, "then", promiseThen);
    const int ARGS_NUM = 2;
    napi_value successFunc = nullptr;
    napi_create_function(env, "successFunc", NAPI_AUTO_LENGTH, promiseSettledCallback, ptr, &successFunc);
    napi_value failFunc = nullptr;
    napi_create_function(env, "failFunc", NAPI_AUTO_LENGTH, promiseSettledCallback, ptr, &failFunc);
    napi_value args[ARGS_NUM] = {successFunc, failFunc};
    napi_value ret = nullptr;
    napi_call_function(env, promiseObj, promiseThen, ARGS_NUM, args, &ret);
}

napi_value ArktsWrapper::registerArkts(napi_env env, napi_callback_info info)
{
    shim::DeviceLog(4, "[jiuwen-arkts] arkts register start.");
    size_t argc = 3; // 期望3个参数
    napi_value args[3] = {nullptr, nullptr, nullptr}; // 存储ArkTS回调函数【就是ArkTS传入的 executeCallback 函数】
    // 获取传入的参数并依次放入参数数组中
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);

    constexpr int CALLBACK_COUNT_ARG_INDEX = 0;
    constexpr int KEY_ARRAY_ARG_INDEX = 1;
    constexpr int CALLBACK_ARRAY_ARG_INDEX = 2;

    // 解析args[0]：数字
    int32_t callbackSize = 0;
    jiuwen::fromNapiValue(env, args[CALLBACK_COUNT_ARG_INDEX], callbackSize);

    // 解析args[1]：字符串数组
    std::vector<std::string> keyArray;
    jiuwen::fromNapiValue(env, args[KEY_ARRAY_ARG_INDEX], keyArray);

    // 解析 args[2]：对象数组
    std::vector<napi_ref> callbackRefArray;
    jiuwen::fromNapiValue(env, args[CALLBACK_ARRAY_ARG_INDEX], callbackRefArray);

    if (callbackSize != static_cast<int32_t>(keyArray.size()) ||
        callbackSize != static_cast<int32_t>(callbackRefArray.size())) {
        return nullptr;
    }

    for (int32_t i = 0; i < callbackSize; i++) {
        std::string key = keyArray[i];
        auto iter = oHCallbackContextMap.find(key);
        if (iter != oHCallbackContextMap.end()) {
            shim::DeviceLog(4, "[jiuwen-arkts] callbackRef key:" + key + " already exists, updating.");
            iter->second->destroy(); // 释放旧 entry 的 NAPI 资源，避免内存泄漏
            oHCallbackContextMap.erase(iter);
        }
        oHCallbackContextMap[key] =
            std::make_shared<jiuwen::CallbackContext>(env, callbackRefArray[i]);

        // 创建线程安全函数, ThreadSafeCallJs 是在非阻塞式线程中安全地调用 ArkTS 回调函数。
        napi_value workName;
        napi_create_string_utf8(env, "ThreadSafeCase", NAPI_AUTO_LENGTH, &workName);
        napi_create_threadsafe_function(env, nullptr, nullptr, workName, 0, 1, nullptr, nullptr, nullptr,
                                        asyncTaskCallback,
                                        &((oHCallbackContextMap[key])->tsFn));
    }

    return nullptr;
}

} // namespace jiuwen

#else
// 宿主构建（PLATFORM_CODE 未置 1）本 TU 无符号产出；放一个内部链接的哑声明，
// 满足“翻译单元至少包含一个声明”，避免部分工具链（MSVC /Za、静态分析器）告警。
namespace {
enum ArktsBridgeHostPlaceholder
{
    kArktsBridgeHostPlaceholderValue = 0
};
} // namespace

#endif // defined(PLATFORM_CODE) && PLATFORM_CODE == 1
