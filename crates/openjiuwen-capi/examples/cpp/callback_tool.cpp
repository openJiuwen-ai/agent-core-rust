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
            "cpp-tool-demo", "Weather assistant", "Uses a C++ weather tool", "", ""
        });
        // See react_stream.cpp: `model_client_config` is required for LLM
        // init, and the top-level `model_name` is what the ReAct loop reads
        // when building the request body — both must be present.
        const std::string config =
            std::string{"{\"model_name\":\""} + model +
            "\",\"model_provider\":\"openai\",\"api_base\":\"" + api_base +
            "\",\"api_key\":\"" + api_key + "\","
            "\"model_client_config\":{\"client_id\":\"cpp-tool-demo\","
            "\"client_provider\":\"openai\",\"api_key\":\"" + api_key +
            "\",\"api_base\":\"" + api_base + "\"},"
            "\"model_config_obj\":{\"model_name\":\"" + model + "\"}}";
        agent.configure(config);

        agent.add_tool({
            "get_weather",
            "get_weather",
            "查询指定城市的天气",
            R"({"type":"object","properties":{"city":{"type":"string"}},"required":["city"]})",
            "{}"
        }, [](openjiuwen::JsonView inputs) {
            std::cout << "[C++ tool input] " << inputs << '\n';
            return openjiuwen::Json{R"({"city":"北京","temperature":28,"condition":"晴"})"};
        });

        auto stream = agent.stream(
            R"({"query":"北京今天温度是多少？如果超过25度提醒我注意防晒。"})");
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
