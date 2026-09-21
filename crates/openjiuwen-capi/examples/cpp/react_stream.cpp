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

        const std::string config =
            std::string{"{\"model_provider\":\"openai\",\"api_base\":\""} + api_base +
            "\",\"api_key\":\"" + api_key + "\",\"model_name\":\"" + model + "\"}";
        agent.configure(config);

        auto stream = agent.stream(R"({"query":"用三句话介绍 openJiuwen"})");
        while (auto event = stream.poll(std::chrono::seconds(30))) {
            std::cout << event->payload << '\n';
            if (event->terminal()) break;
        }
    } catch (const openjiuwen::Error& error) {
        std::cerr << "OpenJiuwen error " << error.code() << ": " << error.what() << '\n';
        return 1;
    }
}
