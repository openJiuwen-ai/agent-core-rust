#include <openjiuwen/openjiuwen.hpp>

#include <cstdlib>
#include <iostream>
#include <string>

int main() {
    const char* api_base = std::getenv("OPENJIUWEN_API_BASE");
    const char* api_key = std::getenv("OPENJIUWEN_API_KEY");
    const char* model = std::getenv("OPENJIUWEN_MODEL");
    if (api_base == nullptr || api_key == nullptr || model == nullptr) {
        std::cerr << "Set OPENJIUWEN_API_BASE, OPENJIUWEN_API_KEY and OPENJIUWEN_MODEL\n";
        return 2;
    }

    try {
        openjiuwen::Runtime runtime;
        openjiuwen::Agent agent(runtime, {
            "cpp-stream-demo", "C++ streaming agent", "C++ to Rust streaming demo", "", ""
        });

        // `model_client_config` is what `ensure_llm` reads to build the LLM
        // client; without it configuring succeeds but the first run fails with
        // "model_client_config is required". The top-level `model_name` is a
        // separate field that the ReAct loop reads when building the request
        // body (react_agent.rs), so both must be set — a nested config alone
        // sends an empty `model` and the provider rejects it.
        const std::string config =
            std::string{"{\"model_name\":\""} + model +
            "\",\"model_provider\":\"openai\",\"api_base\":\"" + api_base +
            "\",\"api_key\":\"" + api_key + "\","
            "\"model_client_config\":{\"client_id\":\"cpp-stream-demo\","
            "\"client_provider\":\"openai\",\"api_key\":\"" + api_key +
            "\",\"api_base\":\"" + api_base + "\"},"
            "\"model_config_obj\":{\"model_name\":\"" + model + "\"}}";
        agent.configure(config);

        auto stream = agent.stream(R"({"query":"用三句话介绍 openJiuwen"})");
        while (auto event = stream.poll(std::chrono::seconds(30))) {
            std::cout << event->payload << '\n';
            if (event->terminal()) {
                return event->type == openjiuwen::StreamEventType::Completed ? 0 : 1;
            }
        }
        std::cerr << "Stream closed or polling timed out before completion\n";
        return 1;
    } catch (const openjiuwen::Error& error) {
        std::cerr << "OpenJiuwen error " << error.code() << ": " << error.what() << '\n';
        return 1;
    }
}
