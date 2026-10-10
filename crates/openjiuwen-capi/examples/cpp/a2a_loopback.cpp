// A2A loopback demo (方案一 线 B C ABI): start a local A2A server, then drive
// the client surface against it — discover_card, client_new (config handle),
// attach (with device_id), re-attach from the same handle (update), detach, a
// second detach expecting NOT_FOUND, and client_free (which never detaches).
//
// The server executor resolves the agent per request; this demo never sends
// A2A messages, so no local agent needs to be registered — attach only fetches
// the card and registers the remote facade.
//
// Build via the crate CMakeLists (target openjiuwen_c_a2a_loopback), then run
// with the capi shared library on the library path.

#include <openjiuwen/openjiuwen.h>

#include <chrono>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <string>
#include <thread>

namespace {

constexpr const char* kBindAddress = "127.0.0.1:19099";
constexpr const char* kEndpoint = "http://127.0.0.1:19099";
constexpr const char* kCardJson = R"({
    "name": "loopback-demo-agent",
    "description": "A2A C ABI loopback demo agent",
    "version": "1.0.0",
    "endpoint": "http://127.0.0.1:19099/a2a/jsonrpc/",
    "skills": [
        {"id": "echo", "name": "echo", "description": "Echo back the input"}
    ],
    "capabilities": {"streaming": true}
})";

openjiuwen_string_view view(const char* value) {
    return {reinterpret_cast<const uint8_t*>(value), std::strlen(value)};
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

}  // namespace

int main() {
    int failures = 0;
    Error error;

    // 1. Server lifecycle: new -> start.
    openjiuwen_a2a_server* server = nullptr;
    if (openjiuwen_a2a_server_new(view(kBindAddress), json_view(kCardJson), &server, &error.inner) !=
        OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_server_new");
        return 1;
    }
    if (openjiuwen_a2a_server_start(server, view("loopback-demo-agent"), &error.inner) !=
        OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_server_start");
        openjiuwen_a2a_server_free(server);
        return 1;
    }
    std::cout << "[1] server started on " << kBindAddress << '\n';

    // start is non-blocking; give the serve task a moment to bind before the
    // client calls hit the listener.
    std::this_thread::sleep_for(std::chrono::milliseconds(500));

    // 2. discover_card: fetch without registering.
    openjiuwen_owned_json card = {};
    if (openjiuwen_a2a_client_discover_card(view(kEndpoint), &card, &error.inner) ==
        OPENJIUWEN_STATUS_OK) {
        print_json("[2] discovered card: ", card);
    } else {
        error.print("openjiuwen_a2a_client_discover_card");
        ++failures;
    }
    openjiuwen_owned_json_free(&card);

    // 3. client_new (config carrier, no network) -> attach with the handle
    // (with device_id as a SoftBus stand-in) -> returns {"agent_id": ...}.
    const std::string attach_config = std::string(R"({"endpoint": ")") + kEndpoint +
                                      R"(", "device_id": "softbus-device-001"})";
    openjiuwen_a2a_client* client = nullptr;
    if (openjiuwen_a2a_client_new(json_view(attach_config), &client, &error.inner) !=
        OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_client_new");
        openjiuwen_a2a_server_free(server);
        return 1;
    }
    openjiuwen_owned_json attached = {};
    std::string agent_id;
    if (openjiuwen_a2a_client_attach(client, &attached, &error.inner) ==
        OPENJIUWEN_STATUS_OK) {
        print_json("[3] attached: ", attached);
        // Minimal {"agent_id": "..."} extraction — demo only, real callers
        // should parse the JSON properly.
        const std::string body(reinterpret_cast<const char*>(attached.data), attached.size);
        const std::string key = "\"agent_id\"";
        const auto key_pos = body.find(key);
        const auto colon = body.find(':', key_pos + key.size());
        const auto open_quote = body.find('"', colon + 1);
        const auto close_quote = body.find('"', open_quote + 1);
        if (open_quote != std::string::npos && close_quote != std::string::npos) {
            agent_id = body.substr(open_quote + 1, close_quote - open_quote - 1);
        }
    } else {
        error.print("openjiuwen_a2a_client_attach");
        ++failures;
    }
    openjiuwen_owned_json_free(&attached);

    // 4. Re-attach from the same handle: the stored config carries the same
    // device_id, so this is the in-place update path and must succeed.
    openjiuwen_owned_json reattached = {};
    if (openjiuwen_a2a_client_attach(client, &reattached, &error.inner) ==
        OPENJIUWEN_STATUS_OK) {
        print_json("[4] re-attached (update): ", reattached);
    } else {
        error.print("openjiuwen_a2a_client_attach (update)");
        ++failures;
    }
    openjiuwen_owned_json_free(&reattached);

    // 5. detach -> OK; 6. detach again -> NOT_FOUND expected.
    if (!agent_id.empty()) {
        if (openjiuwen_a2a_client_detach(view(agent_id.c_str()), &error.inner) ==
            OPENJIUWEN_STATUS_OK) {
            std::cout << "[5] detached " << agent_id << '\n';
        } else {
            error.print("openjiuwen_a2a_client_detach");
            ++failures;
        }
        const openjiuwen_status second =
            openjiuwen_a2a_client_detach(view(agent_id.c_str()), &error.inner);
        if (second == OPENJIUWEN_STATUS_NOT_FOUND) {
            std::cout << "[6] second detach returned NOT_FOUND as expected\n";
        } else {
            std::cerr << "[6] second detach: expected NOT_FOUND, got " << second << '\n';
            ++failures;
        }
    } else {
        std::cerr << "[5/6] skipped: no agent_id from attach\n";
    }

    // 7. Free the client handle. free releases the handle ONLY — it never
    // detaches (the remote agent was already detached above; had it not been,
    // it would stay registered and callable).
    openjiuwen_a2a_client_free(client);
    std::cout << "[7] client handle freed (detach is not implied by free)\n";

    // 8. Server shutdown: stop -> free.
    if (openjiuwen_a2a_server_stop(server, &error.inner) != OPENJIUWEN_STATUS_OK) {
        error.print("openjiuwen_a2a_server_stop");
        ++failures;
    }
    openjiuwen_a2a_server_free(server);
    std::cout << "[8] server stopped and freed\n";

    if (failures == 0) {
        std::cout << "A2A loopback demo: all steps passed\n";
        return 0;
    }
    std::cerr << "A2A loopback demo: " << failures << " step(s) failed\n";
    return 1;
}
