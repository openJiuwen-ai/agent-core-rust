// A2A duplex loopback demo (方案一 线 B + 线 C C ABI): single process, two
// roles on 127.0.0.1, no SA/SoftBus. Verifies the A2A-layer link end to end:
//
//   [1] runtime + callee duplex agent ("手机B", phone-b-weather-agent, no local
//       tools — capi has no add_tool for duplex agents, so the system prompt
//       tells it to answer weather questions directly with demo data)
//   [2] local A2A server bound to the callee agent_id
//   [3] caller duplex agent ("手机A", phone-a-agent, system prompt says it may
//       call remote tools whose names end in "-agent")
//   [4] A2A client new (endpoint + device_id) -> attach -> {"agent_id": ...}
//   [5] expose_ability(caller, remote) — the caller's LLM can now see the
//       remote capability
//   [6] drive the caller with a query (LLM routes to the remote agent,
//       streaming deltas come back)
//   [7] low-level check: a2a_remote_invoke / a2a_remote_invoke_streaming
//       directly, bypassing the LLM router
//   [8] remove_ability + detach (cascading cleanup) -> server stop/free
//
// Model config comes from the environment: API_KEY / API_BASE / MODEL_NAME are
// required, MODEL_PROVIDER is optional (default "OpenAI"). Command line:
//   [--port 9701] [--query "深圳今天天气怎么样"]
//
// Build via the crate CMakeLists (target openjiuwen_c_a2a_duplex_loopback),
// then run with the capi shared library on the library path.

#include <openjiuwen/openjiuwen.h>

#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <string>
#include <thread>

namespace {

constexpr int kDefaultPort = 9701;
constexpr const char* kDefaultQuery = "深圳今天天气怎么样";
constexpr const char* kCalleeAgentId = "phone-b-weather-agent";
constexpr const char* kCallerAgentId = "phone-a-agent";
constexpr const char* kSessionId = "a2a-duplex-loopback-session";

// The callee id doubles as the A2A card name and therefore as the caller-side
// LLM function tool name (remote tool names must end in "-agent"); OpenAI-
// compatible tool calling restricts the function-name charset, so it must
// stay ASCII — a Chinese name would be rejected by the model side.
constexpr const char* kCalleeSystemPrompt =
    "你是手机B上的天气助手。用户会向你询问某个城市的天气。"
    "你没有真实的天气数据源：直接根据常识编造一个合理的天气回答，"
    "并明确说明这是演示数据、不是实时天气。用中文简洁回答。";

constexpr const char* kCallerSystemPrompt =
    "你是手机A上的主控 Agent。用户的问题如果需要天气等你本地不具备的能力，"
    "调用工具列表里以 -agent 结尾的远端工具，把要委托给对方的请求整理成一句完整的中文放入 query 参数，"
    "请求另一台手机（手机B）协助。拿到远端结果后用中文简洁回答用户，不要编造工具没有返回的信息。";

openjiuwen_string_view view(const char* value) {
    return {reinterpret_cast<const uint8_t*>(value), std::strlen(value)};
}

openjiuwen_string_view view(const std::string& value) {
    return {reinterpret_cast<const uint8_t*>(value.data()), value.size()};
}

openjiuwen_json_view json_view(const char* value) {
    return {reinterpret_cast<const uint8_t*>(value), std::strlen(value)};
}

openjiuwen_json_view json_view(const std::string& value) {
    return {reinterpret_cast<const uint8_t*>(value.data()), value.size()};
}

struct Error {
    openjiuwen_error inner{};

    ~Error() { openjiuwen_error_free(&inner); }
    Error(const Error&) = delete;
    Error& operator=(const Error&) = delete;

    void print(const char* what) const {
        std::cerr << what << " failed (status message): ";
        if (inner.message.data != nullptr) {
            std::cerr.write(reinterpret_cast<const char*>(inner.message.data),
                            static_cast<std::streamsize>(inner.message.size));
        }
        std::cerr << '\n';
    }
};

void print_json(const char* label, const openjiuwen_owned_json& json) {
    std::cout << label;
    if (json.data != nullptr) {
        std::cout.write(reinterpret_cast<const char*>(json.data),
                        static_cast<std::streamsize>(json.size));
    }
    std::cout << '\n';
}

// Minimal {"agent_id": "..."} extraction — demo only, real callers should
// parse the JSON properly.
std::string extract_agent_id(const openjiuwen_owned_json& json) {
    if (json.data == nullptr) {
        return {};
    }
    const std::string body(reinterpret_cast<const char*>(json.data), json.size);
    const std::string key = "\"agent_id\"";
    const auto key_pos = body.find(key);
    if (key_pos == std::string::npos) {
        return {};
    }
    const auto colon = body.find(':', key_pos + key.size());
    const auto open_quote = body.find('"', colon + 1);
    const auto close_quote = body.find('"', open_quote + 1);
    if (open_quote == std::string::npos || close_quote == std::string::npos) {
        return {};
    }
    return body.substr(open_quote + 1, close_quote - open_quote - 1);
}

// required_env in the spirit of a2a_phone_a.rs: empty/missing is an error.
std::string required_env(const char* name, bool& ok) {
    const char* value = std::getenv(name);
    if (value == nullptr || *value == '\0') {
        std::cerr << "缺少环境变量 " << name
                  << "：请设置 API_KEY / API_BASE / MODEL_NAME（MODEL_PROVIDER 可选，默认 OpenAI）\n";
        ok = false;
        return {};
    }
    return value;
}

std::string optional_env(const char* name, const char* fallback) {
    const char* value = std::getenv(name);
    return (value != nullptr && *value != '\0') ? value : fallback;
}

// Duplex agent config JSON (see the openjiuwen_duplex_agent_new contract:
// everything is baked in at new time, there is no separate configure call).
std::string make_agent_config(const std::string& provider, const std::string& api_key,
                              const std::string& api_base, const std::string& model_name,
                              const char* system_prompt, int max_iterations) {
    std::string config = "{";
    config += "\"model_provider\":\"" + provider + "\",";
    config += "\"api_key\":\"" + api_key + "\",";
    config += "\"api_base\":\"" + api_base + "\",";
    config += "\"model_name\":\"" + model_name + "\",";
    config += "\"verify_ssl\":true,";
    config += "\"max_iterations\":" + std::to_string(max_iterations) + ",";
    config += "\"llm_streaming\":true,";
    config += "\"system_prompt\":\"";
    for (const char* p = system_prompt; *p != '\0'; ++p) {
        if (*p == '"' || *p == '\\') {
            config += '\\';
        }
        config += *p;
    }
    config += "\"}";
    return config;
}

openjiuwen_agent_card make_card(const char* id, const char* name, const char* description) {
    openjiuwen_agent_card card{};
    card.struct_size = sizeof(openjiuwen_agent_card);
    card.id = view(id);
    card.name = view(name);
    card.description = view(description);
    card.input_params = json_view("{}");
    card.output_params = json_view("{}");
    return card;
}

// Poll a duplex agent stream: print CHUNK payload increments, stop on the
// COMPLETED / ERROR / CANCELLED terminal event. Returns false on failure.
bool drive_duplex_stream(openjiuwen_duplex_agent_stream* stream, Error& error) {
    bool ok = true;
    for (;;) {
        openjiuwen_stream_event event{};
        const openjiuwen_status status =
            openjiuwen_duplex_agent_stream_poll(stream, 30'000, &event, &error.inner);
        if (status == OPENJIUWEN_STATUS_TIMEOUT) {
            continue;  // no event within 30s — keep waiting
        }
        if (status == OPENJIUWEN_STATUS_CLOSED) {
            std::cout << "      (stream closed)\n";
            break;
        }
        if (status != OPENJIUWEN_STATUS_OK) {
            error.print("openjiuwen_duplex_agent_stream_poll");
            ok = false;
            break;
        }
        switch (event.type) {
            case OPENJIUWEN_STREAM_EVENT_CHUNK:
                print_json("      << chunk: ", event.payload);
                break;
            case OPENJIUWEN_STREAM_EVENT_COMPLETED:
                print_json("      == completed: ", event.payload);
                break;
            case OPENJIUWEN_STREAM_EVENT_ERROR:
                print_json("      !! error: ", event.payload);
                ok = false;
                break;
            case OPENJIUWEN_STREAM_EVENT_CANCELLED:
                print_json("      -- cancelled: ", event.payload);
                ok = false;
                break;
            default:
                print_json("      ?? unknown event: ", event.payload);
                break;
        }
        const bool terminal = event.type == OPENJIUWEN_STREAM_EVENT_COMPLETED ||
                              event.type == OPENJIUWEN_STREAM_EVENT_ERROR ||
                              event.type == OPENJIUWEN_STREAM_EVENT_CANCELLED;
        openjiuwen_agent_stream_event_free(&event);
        if (terminal) {
            break;
        }
    }
    return ok;
}

// Same poll loop for the a2a_remote_invoke_streaming handle (the
// openjiuwen_agent_stream* type driven by openjiuwen_agent_stream_poll).
bool drive_remote_stream(openjiuwen_agent_stream* stream, Error& error) {
    bool ok = true;
    for (;;) {
        openjiuwen_stream_event event{};
        const openjiuwen_status status =
            openjiuwen_agent_stream_poll(stream, 30'000, &event, &error.inner);
        if (status == OPENJIUWEN_STATUS_TIMEOUT) {
            continue;
        }
        if (status == OPENJIUWEN_STATUS_CLOSED) {
            std::cout << "      (stream closed)\n";
            break;
        }
        if (status != OPENJIUWEN_STATUS_OK) {
            error.print("openjiuwen_agent_stream_poll");
            ok = false;
            break;
        }
        switch (event.type) {
            case OPENJIUWEN_STREAM_EVENT_CHUNK:
                print_json("      << chunk: ", event.payload);
                break;
            case OPENJIUWEN_STREAM_EVENT_COMPLETED:
                print_json("      == completed: ", event.payload);
                break;
            case OPENJIUWEN_STREAM_EVENT_ERROR:
                print_json("      !! error: ", event.payload);
                ok = false;
                break;
            case OPENJIUWEN_STREAM_EVENT_CANCELLED:
                print_json("      -- cancelled: ", event.payload);
                ok = false;
                break;
            default:
                print_json("      ?? unknown event: ", event.payload);
                break;
        }
        const bool terminal = event.type == OPENJIUWEN_STREAM_EVENT_COMPLETED ||
                              event.type == OPENJIUWEN_STREAM_EVENT_ERROR ||
                              event.type == OPENJIUWEN_STREAM_EVENT_CANCELLED;
        openjiuwen_agent_stream_event_free(&event);
        if (terminal) {
            break;
        }
    }
    return ok;
}

}  // namespace

int main(int argc, char** argv) {
    int port = kDefaultPort;
    std::string query = kDefaultQuery;
    for (int i = 1; i < argc; ++i) {
        const std::string arg = argv[i];
        if (arg == "--port" && i + 1 < argc) {
            port = std::atoi(argv[++i]);
            if (port <= 0 || port > 65535) {
                std::cerr << "--port 必须是合法端口号\n";
                return 2;
            }
        } else if (arg == "--query" && i + 1 < argc) {
            query = argv[++i];
        }
    }

    bool env_ok = true;
    const std::string api_key = required_env("API_KEY", env_ok);
    const std::string api_base = required_env("API_BASE", env_ok);
    const std::string model_name = required_env("MODEL_NAME", env_ok);
    if (!env_ok) {
        return 2;
    }
    const std::string provider = optional_env("MODEL_PROVIDER", "OpenAI");

    const std::string bind_address = "127.0.0.1:" + std::to_string(port);
    const std::string endpoint = "http://" + bind_address;
    const std::string rpc_endpoint = endpoint + "/a2a/jsonrpc/";

    std::cout << "[loopback] endpoint=" << endpoint << " query=\"" << query << "\"\n";

    int failures = 0;
    Error error;

    // [1] Runtime + callee duplex agent ("手机B"). The callee has no local
    // tools — capi has no add_tool for duplex agents — so its system prompt
    // tells it to answer weather questions directly with demo data.
    openjiuwen_runtime_options runtime_options{};
    runtime_options.struct_size = sizeof(openjiuwen_runtime_options);
    runtime_options.worker_threads = 0;  // core default
    openjiuwen_runtime* runtime = nullptr;
    if (openjiuwen_runtime_new(&runtime_options, &runtime, &error.inner) != OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_runtime_new");
        return 1;
    }
    if (openjiuwen_runtime_start(runtime, &error.inner) != OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_runtime_start");
        openjiuwen_runtime_free(runtime);
        return 1;
    }

    const std::string callee_config = make_agent_config(
        provider, api_key, api_base, model_name, kCalleeSystemPrompt, /*max_iterations=*/5);
    openjiuwen_agent_card callee_card =
        make_card(kCalleeAgentId, "phone-b-weather-agent",
                  "手机B 本地 Agent：提供天气查询能力（演示数据）");
    openjiuwen_duplex_agent* callee = nullptr;
    if (openjiuwen_duplex_agent_new(runtime, &callee_card, json_view(callee_config), &callee,
                                    &error.inner) != OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_duplex_agent_new (callee)");
        openjiuwen_runtime_stop(runtime);
        openjiuwen_runtime_free(runtime);
        return 1;
    }
    std::cout << "[1] runtime started; callee duplex agent registered: " << kCalleeAgentId
              << '\n';

    // [2] Local A2A server ("手机B" 被调方): card_json describes the weather
    // capability; start binds the executor to the callee agent_id.
    const std::string card_json = std::string(R"({
        "name": ")") + kCalleeAgentId + R"(",
        "description": "手机B 上的个人助手 Agent：提供天气查询能力。当其他设备（如手机A）需要查询某个城市的天气时，可以把问题发送给它，它会返回天气结果（演示数据）。",
        "version": "1.0.0",
        "endpoint": ")" + rpc_endpoint + R"(",
        "capabilities": {"streaming": true, "pushNotifications": false, "extendedAgentCard": false},
        "skills": [{
            "id": "weather-query",
            "name": "天气查询",
            "description": "查询指定城市的天气情况，返回天气状况与温度（演示数据）",
            "tags": ["weather", "天气", "a2a"]
        }]
    })";
    openjiuwen_a2a_server* server = nullptr;
    if (openjiuwen_a2a_server_new(view(bind_address), json_view(card_json), &server,
                                  &error.inner) != OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_server_new");
        openjiuwen_duplex_agent_free(callee);
        openjiuwen_runtime_stop(runtime);
        openjiuwen_runtime_free(runtime);
        return 1;
    }
    if (openjiuwen_a2a_server_start(server, view(kCalleeAgentId), &error.inner) !=
        OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_server_start");
        openjiuwen_a2a_server_free(server);
        openjiuwen_duplex_agent_free(callee);
        openjiuwen_runtime_stop(runtime);
        openjiuwen_runtime_free(runtime);
        return 1;
    }
    std::cout << "[2] A2A server started on " << bind_address
              << " (agent_id=" << kCalleeAgentId << ")\n";

    // start is non-blocking; give the serve task a moment to bind before the
    // client calls hit the listener.
    std::this_thread::sleep_for(std::chrono::milliseconds(500));

    // [3] Caller duplex agent ("手机A" 主控方): the system prompt tells it it
    // may call remote tools whose names end in "-agent".
    const std::string caller_config = make_agent_config(
        provider, api_key, api_base, model_name, kCallerSystemPrompt, /*max_iterations=*/6);
    openjiuwen_agent_card caller_card =
        make_card(kCallerAgentId, "phone-a-agent",
                  "手机A 主控 Agent：可调用远端手机B的能力");
    openjiuwen_duplex_agent* caller = nullptr;
    if (openjiuwen_duplex_agent_new(runtime, &caller_card, json_view(caller_config), &caller,
                                    &error.inner) != OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_duplex_agent_new (caller)");
        ++failures;
    } else {
        std::cout << "[3] caller duplex agent registered: " << kCallerAgentId << '\n';
    }

    // [4] A2A client: new (config carrier, no network) -> attach (fetches the
    // card, registers the remote facade) -> {"agent_id": ...}.
    const std::string attach_config = std::string(R"({"endpoint": ")") + endpoint +
                                      R"(", "device_id": "phone-b"})";
    openjiuwen_a2a_client* client = nullptr;
    std::string remote_id;
    if (openjiuwen_a2a_client_new(json_view(attach_config), &client, &error.inner) !=
        OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_client_new");
        ++failures;
    } else {
        openjiuwen_owned_json attached = {};
        if (openjiuwen_a2a_client_attach(client, &attached, &error.inner) ==
            OPENJIUWEN_STATUS_OK) {
            print_json("[4] attached: ", attached);
            remote_id = extract_agent_id(attached);
        } else {
            error.print("openjiuwen_a2a_client_attach");
            ++failures;
        }
        openjiuwen_owned_json_free(&attached);
    }

    // [5] expose_ability: register the remote card on the caller's ability
    // manager so the caller LLM can see and route to the remote capability.
    if (caller != nullptr && !remote_id.empty()) {
        if (openjiuwen_a2a_expose_ability(view(kCallerAgentId), view(remote_id),
                                          &error.inner) == OPENJIUWEN_STATUS_OK) {
            std::cout << "[5] exposed remote ability: " << remote_id << " -> "
                      << kCallerAgentId << '\n';
        } else {
            error.print("openjiuwen_a2a_expose_ability");
            ++failures;
        }
    } else {
        std::cerr << "[5] skipped: caller agent or remote_id unavailable\n";
        ++failures;
    }

    // [6] Drive the caller with the user query (streaming). The LLM should
    // route to the remote "-agent" tool; the remote deltas come back as
    // stream chunks.
    const std::string inputs =
        std::string(R"({"query":")") + query + R"(", "conversation_id":")" + kSessionId + R"("})";
    if (caller != nullptr && !remote_id.empty()) {
        openjiuwen_invoke_options invoke_options{};
        invoke_options.struct_size = sizeof(openjiuwen_invoke_options);
        invoke_options.session_id = view(kSessionId);
        invoke_options.timeout_ms = 0;  // no capi-side timeout
        std::cout << "[6] caller stream: " << query << '\n';
        openjiuwen_duplex_agent_stream* stream = nullptr;
        if (openjiuwen_duplex_agent_stream_start(caller, json_view(inputs), &invoke_options, &stream,
                                           &error.inner) == OPENJIUWEN_STATUS_OK) {
            if (!drive_duplex_stream(stream, error)) {
                ++failures;
            }
            openjiuwen_duplex_agent_stream_free(stream);
        } else {
            error.print("openjiuwen_duplex_agent_stream_start");
            ++failures;
        }
    } else {
        std::cerr << "[6] skipped: caller agent unavailable\n";
        ++failures;
    }

    // [7] Low-level check: bypass the LLM router and hit the attached remote
    // agent directly — a2a_remote_invoke (blocking) and
    // a2a_remote_invoke_streaming (polled stream).
    if (!remote_id.empty()) {
        openjiuwen_owned_json direct = {};
        if (openjiuwen_a2a_remote_invoke(view(remote_id), json_view(inputs),
                                         /*timeout_seconds=*/0, &direct,
                                         &error.inner) == OPENJIUWEN_STATUS_OK) {
            print_json("[7] remote_invoke result: ", direct);
        } else {
            error.print("openjiuwen_a2a_remote_invoke");
            ++failures;
        }
        openjiuwen_owned_json_free(&direct);

        openjiuwen_agent_stream* remote_stream = nullptr;
        if (openjiuwen_a2a_remote_invoke_streaming(view(remote_id), json_view(inputs),
                                                   &remote_stream,
                                                   &error.inner) == OPENJIUWEN_STATUS_OK) {
            std::cout << "[7] remote_invoke_streaming:\n";
            if (!drive_remote_stream(remote_stream, error)) {
                ++failures;
            }
            openjiuwen_agent_stream_free(remote_stream);
        } else {
            error.print("openjiuwen_a2a_remote_invoke_streaming");
            ++failures;
        }
    } else {
        std::cerr << "[7] skipped: no remote_id from attach\n";
        ++failures;
    }

    // [8] Cleanup: remove_ability + detach (detach also cascades the removal),
    // then client_free, server stop/free, agent frees, runtime stop/free.
    if (!remote_id.empty()) {
        if (openjiuwen_a2a_remove_ability(view(kCallerAgentId), view(remote_id),
                                          &error.inner) == OPENJIUWEN_STATUS_OK) {
            std::cout << "[8] removed remote ability: " << remote_id << '\n';
        } else {
            error.print("openjiuwen_a2a_remove_ability");
            ++failures;
        }
        if (openjiuwen_a2a_client_detach(view(remote_id), &error.inner) ==
            OPENJIUWEN_STATUS_OK) {
            std::cout << "[8] detached " << remote_id << '\n';
        } else {
            error.print("openjiuwen_a2a_client_detach");
            ++failures;
        }
    }
    if (client != nullptr) {
        openjiuwen_a2a_client_free(client);
    }
    if (openjiuwen_a2a_server_stop(server, &error.inner) != OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_server_stop");
        ++failures;
    }
    openjiuwen_a2a_server_free(server);
    if (caller != nullptr) {
        openjiuwen_duplex_agent_free(caller);
    }
    openjiuwen_duplex_agent_free(callee);
    openjiuwen_runtime_stop(runtime);
    openjiuwen_runtime_free(runtime);
    std::cout << "[8] server stopped/freed; agents and runtime freed\n";

    if (failures == 0) {
        std::cout << "A2A duplex loopback demo: all steps passed\n";
        return 0;
    }
    std::cerr << "A2A duplex loopback demo: " << failures << " step(s) failed\n";
    return 1;
}
