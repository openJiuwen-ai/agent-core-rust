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

class Runtime {
public:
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

private:
    openjiuwen_runtime* handle_ = nullptr;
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
        auto* holder = new CallbackHolder(std::move(callback));
        const openjiuwen_tool_card native_card{
            sizeof(native_card), string_view(card.id), string_view(card.name),
            string_view(card.description), json_view(card.input_params),
            json_view(card.properties)};
        const openjiuwen_tool_callbacks callbacks{
            sizeof(callbacks), holder, &invoke_tool, &destroy_tool};
        openjiuwen_error error{};
        const auto status = openjiuwen_react_agent_add_tool(
            handle_, &native_card, &callbacks, &error);
        if (status != OPENJIUWEN_STATUS_OK) {
            delete holder;
        }
        check(status, error);
    }

private:
    struct CallbackHolder {
        explicit CallbackHolder(ToolCallback value) : callback(std::move(value)) {}
        ToolCallback callback;
        std::mutex mutex;
    };

    static openjiuwen_status invoke_tool(
        void* userdata,
        openjiuwen_json_view inputs,
        openjiuwen_owned_json* output,
        openjiuwen_error* error) noexcept {
        auto* holder = static_cast<CallbackHolder*>(userdata);
        try {
            const JsonView input{
                reinterpret_cast<const char*>(inputs.data), inputs.size};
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

    static void destroy_tool(void* userdata) noexcept {
        delete static_cast<CallbackHolder*>(userdata);
    }

    static openjiuwen_invoke_options make_options(const InvokeOptions& options) noexcept {
        return {sizeof(openjiuwen_invoke_options), string_view(options.session_id),
                static_cast<uint64_t>(options.timeout.count())};
    }

    openjiuwen_react_agent* handle_ = nullptr;
};

} // namespace openjiuwen

#endif
