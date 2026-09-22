#ifndef OPENJIUWEN_OPENJIUWEN_HPP
#define OPENJIUWEN_OPENJIUWEN_HPP

#include "openjiuwen.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <mutex>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>

namespace openjiuwen {

using Json = std::string;
using JsonView = std::string_view;

inline openjiuwen_string_view string_view(std::string_view value) noexcept {
    return {reinterpret_cast<const uint8_t*>(value.data()), value.size()};
}

inline openjiuwen_json_view json_view(std::string_view value) noexcept {
    return {reinterpret_cast<const uint8_t*>(value.data()), value.size()};
}

class Error : public std::runtime_error {
public:
    Error(int code, const std::string& message) : std::runtime_error(message), code_(code) {}
    int code() const noexcept { return code_; }
private:
    int code_;
};

inline std::string copy(openjiuwen_owned_string value) {
    return value.data == nullptr
        ? std::string{}
        : std::string(reinterpret_cast<const char*>(value.data), value.size);
}

inline std::string copy(openjiuwen_owned_json value) {
    return value.data == nullptr
        ? std::string{}
        : std::string(reinterpret_cast<const char*>(value.data), value.size);
}

inline void check(openjiuwen_status status, openjiuwen_error& error) {
    if (status == OPENJIUWEN_STATUS_OK) {
        openjiuwen_error_free(&error);
        return;
    }
    auto message = copy(error.message);
    const int code = error.code == 0 ? status : error.code;
    openjiuwen_error_free(&error);
    throw Error(code, message.empty() ? "OpenJiuwen call failed" : message);
}

struct AgentCard {
    std::string id;
    std::string name;
    std::string description;
    Json input_params;
    Json output_params;
};

struct ToolCard {
    std::string id;
    std::string name;
    std::string description;
    Json input_params;
    Json properties;
};

struct InvokeOptions {
    std::string session_id;
    std::chrono::milliseconds timeout{0};
};

namespace detail {

struct ToolCallbackHolder {
    explicit ToolCallbackHolder(std::function<Json(JsonView)> value)
        : callback(std::move(value)) {}
    std::function<Json(JsonView)> callback;
    std::mutex mutex;
};

inline openjiuwen_status invoke_tool(
    void* userdata,
    openjiuwen_json_view inputs,
    openjiuwen_owned_json* output,
    openjiuwen_error* error) noexcept {
    auto* holder = static_cast<ToolCallbackHolder*>(userdata);
    try {
        const JsonView input{reinterpret_cast<const char*>(inputs.data), inputs.size};
        std::lock_guard<std::mutex> lock(holder->mutex);
        const auto result = holder->callback(input);
        return openjiuwen_owned_json_clone(json_view(result), output, error);
    } catch (const std::exception& exception) {
        const auto message = std::string_view(exception.what());
        openjiuwen_error_set_message(
            error, OPENJIUWEN_STATUS_CALLBACK_ERROR, string_view(message));
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    } catch (...) {
        constexpr std::string_view message = "unknown C++ tool callback exception";
        openjiuwen_error_set_message(
            error, OPENJIUWEN_STATUS_CALLBACK_ERROR, string_view(message));
        return OPENJIUWEN_STATUS_CALLBACK_ERROR;
    }
}

inline void destroy_tool(void* userdata) noexcept {
    delete static_cast<ToolCallbackHolder*>(userdata);
}

} // namespace detail

class Runtime {
public:
    using ToolCallback = std::function<Json(JsonView)>;
    explicit Runtime(uint32_t worker_threads = 0) {
        openjiuwen_runtime_options options{sizeof(options), worker_threads};
        openjiuwen_error error{};
        check(openjiuwen_runtime_new(&options, &handle_, &error), error);
        try {
            check(openjiuwen_runtime_start(handle_, &error), error);
        } catch (...) {
            openjiuwen_runtime_free(handle_);
            handle_ = nullptr;
            throw;
        }
    }

    ~Runtime() {
        if (handle_ != nullptr) {
            openjiuwen_runtime_stop(handle_);
            openjiuwen_runtime_free(handle_);
        }
    }

    Runtime(const Runtime&) = delete;
    Runtime& operator=(const Runtime&) = delete;
    Runtime(Runtime&& other) noexcept : handle_(std::exchange(other.handle_, nullptr)) {}
    Runtime& operator=(Runtime&& other) noexcept {
        if (this != &other) {
            if (handle_ != nullptr) {
                openjiuwen_runtime_stop(handle_);
                openjiuwen_runtime_free(handle_);
            }
            handle_ = std::exchange(other.handle_, nullptr);
        }
        return *this;
    }

    openjiuwen_runtime* native_handle() const noexcept { return handle_; }

    void register_tool(const ToolCard& card, ToolCallback callback) {
        auto* holder = new detail::ToolCallbackHolder(std::move(callback));
        const openjiuwen_tool_card native_card{
            sizeof(native_card), string_view(card.id), string_view(card.name),
            string_view(card.description), json_view(card.input_params),
            json_view(card.properties)};
        const openjiuwen_tool_callbacks callbacks{
            sizeof(callbacks), holder, &detail::invoke_tool, &detail::destroy_tool};
        openjiuwen_error error{};
        const auto status = openjiuwen_resource_register_tool(
            handle_, &native_card, &callbacks, &error);
        if (status != OPENJIUWEN_STATUS_OK) {
            delete holder;
        }
        check(status, error);
    }

    void unregister_tool(std::string_view name) {
        openjiuwen_error error{};
        check(openjiuwen_resource_unregister_tool(handle_, string_view(name), &error), error);
    }

    Json list_tools() const {
        openjiuwen_owned_json output{};
        openjiuwen_error error{};
        check(openjiuwen_resource_list_tools(handle_, &output, &error), error);
        auto result = copy(output);
        openjiuwen_owned_json_free(&output);
        return result;
    }

private:
    openjiuwen_runtime* handle_ = nullptr;
};

class ResourceManager {
public:
    using ToolCallback = Runtime::ToolCallback;

    explicit ResourceManager(Runtime& runtime) noexcept : runtime_(runtime) {}

    void register_tool(const ToolCard& card, ToolCallback callback) {
        runtime_.register_tool(card, std::move(callback));
    }

    void unregister_tool(std::string_view name) {
        runtime_.unregister_tool(name);
    }

    Json list_tools() const { return runtime_.list_tools(); }

private:
    Runtime& runtime_;
};

class Workflow {
public:
    explicit Workflow(JsonView config = {}) {
        openjiuwen_error error{};
        check(openjiuwen_workflow_new(json_view(config), &handle_, &error), error);
    }
    ~Workflow() { if (handle_ != nullptr) openjiuwen_workflow_free(handle_); }
    Workflow(const Workflow&) = delete;
    Workflow& operator=(const Workflow&) = delete;
    Workflow(Workflow&& other) noexcept : handle_(std::exchange(other.handle_, nullptr)) {}
    Workflow& operator=(Workflow&& other) noexcept {
        if (this != &other) {
            if (handle_ != nullptr) openjiuwen_workflow_free(handle_);
            handle_ = std::exchange(other.handle_, nullptr);
        }
        return *this;
    }

    void add_component(JsonView component) {
        openjiuwen_error error{};
        check(openjiuwen_workflow_add_component(handle_, json_view(component), &error), error);
    }

    void add_connect(std::string_view source, std::string_view target) {
        openjiuwen_error error{};
        check(openjiuwen_workflow_add_connect(
            handle_, string_view(source), string_view(target), &error), error);
    }

    void add_condition_connect(
        std::string_view source,
        std::string_view target,
        std::string_view condition) {
        openjiuwen_error error{};
        check(openjiuwen_workflow_add_condition_connect(
            handle_, string_view(source), string_view(target), string_view(condition), &error), error);
    }

    Json config() const {
        openjiuwen_owned_json output{};
        openjiuwen_error error{};
        check(openjiuwen_workflow_config(handle_, &output, &error), error);
        auto result = copy(output);
        openjiuwen_owned_json_free(&output);
        return result;
    }

private:
    openjiuwen_workflow* handle_ = nullptr;
};

class TaskTraceManager {
public:
    using SidecarFlusher = std::function<void(std::string_view, JsonView)>;

    static Json list_task_ids(size_t offset = 0, size_t limit = 0) {
        openjiuwen_owned_json output{};
        openjiuwen_error error{};
        check(openjiuwen_trace_list_task_ids(offset, limit, &output, &error), error);
        auto result = copy(output);
        openjiuwen_owned_json_free(&output);
        return result;
    }

    static Json task_spans(std::string_view task_id) {
        openjiuwen_owned_json output{};
        openjiuwen_error error{};
        check(openjiuwen_trace_get_task_spans(string_view(task_id), &output, &error), error);
        auto result = copy(output);
        openjiuwen_owned_json_free(&output);
        return result;
    }

    static void record_external_span(
        std::string_view task_id,
        std::string_view trace_id,
        std::string_view name,
        int64_t start_time_ms,
        int64_t end_time_ms) {
        openjiuwen_error error{};
        check(openjiuwen_trace_record_external_span(
            string_view(task_id), string_view(trace_id), string_view(name),
            start_time_ms, end_time_ms, &error), error);
    }

    static void register_sidecar_flusher(SidecarFlusher callback) {
        auto* holder = new FlusherHolder(std::move(callback));
        const openjiuwen_trace_callbacks callbacks{
            sizeof(callbacks), holder, &flush, &destroy_flusher};
        openjiuwen_error error{};
        const auto status = openjiuwen_trace_register_sidecar_flusher(&callbacks, &error);
        if (status != OPENJIUWEN_STATUS_OK) {
            delete holder;
        }
        check(status, error);
    }

    static void unregister_sidecar_flusher() {
        openjiuwen_error error{};
        check(openjiuwen_trace_register_sidecar_flusher(nullptr, &error), error);
    }

private:
    struct FlusherHolder {
        explicit FlusherHolder(SidecarFlusher value) : callback(std::move(value)) {}
        SidecarFlusher callback;
        std::mutex mutex;
    };

    static void flush(
        void* userdata,
        openjiuwen_string_view task_id,
        openjiuwen_json_view spans) noexcept {
        auto* holder = static_cast<FlusherHolder*>(userdata);
        try {
            std::lock_guard<std::mutex> lock(holder->mutex);
            holder->callback(
                std::string_view(reinterpret_cast<const char*>(task_id.data), task_id.size),
                JsonView(reinterpret_cast<const char*>(spans.data), spans.size));
        } catch (...) {
            // The C trace callback cannot report errors. Keep exceptions inside C++.
        }
    }

    static void destroy_flusher(void* userdata) noexcept {
        delete static_cast<FlusherHolder*>(userdata);
    }
};

enum class StreamEventType : int32_t {
    Chunk = OPENJIUWEN_STREAM_EVENT_CHUNK,
    Completed = OPENJIUWEN_STREAM_EVENT_COMPLETED,
    Error = OPENJIUWEN_STREAM_EVENT_ERROR,
    Cancelled = OPENJIUWEN_STREAM_EVENT_CANCELLED
};

struct StreamEvent {
    StreamEventType type;
    Json payload;
    bool terminal() const noexcept {
        return type == StreamEventType::Completed ||
               type == StreamEventType::Error ||
               type == StreamEventType::Cancelled;
    }
};

class Stream {
public:
    explicit Stream(openjiuwen_agent_stream* handle) noexcept : handle_(handle) {}
    ~Stream() { if (handle_ != nullptr) openjiuwen_agent_stream_free(handle_); }
    Stream(const Stream&) = delete;
    Stream& operator=(const Stream&) = delete;
    Stream(Stream&& other) noexcept : handle_(std::exchange(other.handle_, nullptr)) {}
    Stream& operator=(Stream&& other) noexcept {
        if (this != &other) {
            if (handle_ != nullptr) openjiuwen_agent_stream_free(handle_);
            handle_ = std::exchange(other.handle_, nullptr);
        }
        return *this;
    }

    std::optional<StreamEvent> poll(std::chrono::milliseconds timeout = std::chrono::milliseconds{0}) {
        openjiuwen_stream_event event{};
        event.struct_size = sizeof(event);
        openjiuwen_error error{};
        const auto status = openjiuwen_agent_stream_poll(
            handle_, static_cast<uint64_t>(timeout.count()), &event, &error);
        if (status == OPENJIUWEN_STATUS_TIMEOUT || status == OPENJIUWEN_STATUS_CLOSED) {
            openjiuwen_error_free(&error);
            return std::nullopt;
        }
        check(status, error);
        StreamEvent result{static_cast<StreamEventType>(event.type), copy(event.payload)};
        openjiuwen_agent_stream_event_free(&event);
        return result;
    }

    void cancel() {
        openjiuwen_error error{};
        check(openjiuwen_agent_stream_cancel(handle_, &error), error);
    }

private:
    openjiuwen_agent_stream* handle_ = nullptr;
};

class Agent {
public:
    using ToolCallback = std::function<Json(JsonView)>;

    Agent(Runtime& runtime, const AgentCard& card) {
        const openjiuwen_agent_card native{
            sizeof(native), string_view(card.id), string_view(card.name),
            string_view(card.description), json_view(card.input_params),
            json_view(card.output_params)};
        openjiuwen_error error{};
        check(openjiuwen_react_agent_new(
            runtime.native_handle(), &native, &handle_, &error), error);
    }

    ~Agent() { if (handle_ != nullptr) openjiuwen_react_agent_free(handle_); }
    Agent(const Agent&) = delete;
    Agent& operator=(const Agent&) = delete;
    Agent(Agent&& other) noexcept : handle_(std::exchange(other.handle_, nullptr)) {}
    Agent& operator=(Agent&& other) noexcept {
        if (this != &other) {
            if (handle_ != nullptr) openjiuwen_react_agent_free(handle_);
            handle_ = std::exchange(other.handle_, nullptr);
        }
        return *this;
    }

    void configure(JsonView config) {
        openjiuwen_error error{};
        check(openjiuwen_react_agent_configure(handle_, json_view(config), &error), error);
    }

    Json invoke(JsonView inputs, const InvokeOptions& options = {}) {
        const auto native_options = make_options(options);
        openjiuwen_owned_json output{};
        openjiuwen_error error{};
        check(openjiuwen_react_agent_invoke(
            handle_, json_view(inputs), &native_options, &output, &error), error);
        auto result = copy(output);
        openjiuwen_owned_json_free(&output);
        return result;
    }

    Json card() const {
        openjiuwen_owned_json output{};
        openjiuwen_error error{};
        check(openjiuwen_react_agent_card(handle_, &output, &error), error);
        auto result = copy(output);
        openjiuwen_owned_json_free(&output);
        return result;
    }

    Stream stream(JsonView inputs, const InvokeOptions& options = {}) {
        const auto native_options = make_options(options);
        openjiuwen_agent_stream* output = nullptr;
        openjiuwen_error error{};
        check(openjiuwen_react_agent_stream(
            handle_, json_view(inputs), &native_options, &output, &error), error);
        return Stream(output);
    }

    void add_tool(const ToolCard& card, ToolCallback callback) {
        auto* holder = new detail::ToolCallbackHolder(std::move(callback));
        const openjiuwen_tool_card native_card{
            sizeof(native_card), string_view(card.id), string_view(card.name),
            string_view(card.description), json_view(card.input_params),
            json_view(card.properties)};
        const openjiuwen_tool_callbacks callbacks{
            sizeof(callbacks), holder, &detail::invoke_tool, &detail::destroy_tool};
        openjiuwen_error error{};
        const auto status = openjiuwen_react_agent_add_tool(
            handle_, &native_card, &callbacks, &error);
        if (status != OPENJIUWEN_STATUS_OK) {
            delete holder;
        }
        check(status, error);
    }

    void add_registered_tool(std::string_view name) {
        openjiuwen_error error{};
        check(openjiuwen_react_agent_add_registered_tool(
            handle_, string_view(name), &error), error);
    }

    void cancel(std::string_view task_id = {}, std::string_view session_id = {}) {
        openjiuwen_error error{};
        check(openjiuwen_react_agent_cancel(
            handle_, string_view(task_id), string_view(session_id), &error), error);
    }

    void submit_user_input_response(std::string_view session_id, JsonView response) {
        openjiuwen_error error{};
        check(openjiuwen_react_agent_submit_user_input_response(
            handle_, string_view(session_id), json_view(response), &error), error);
    }

private:
    static openjiuwen_invoke_options make_options(const InvokeOptions& options) noexcept {
        return {sizeof(openjiuwen_invoke_options), string_view(options.session_id),
                static_cast<uint64_t>(options.timeout.count())};
    }

    openjiuwen_react_agent* handle_ = nullptr;
};

} // namespace openjiuwen

#endif
