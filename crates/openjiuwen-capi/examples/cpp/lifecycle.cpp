#include <openjiuwen/openjiuwen.hpp>

#include <iostream>

int main() {
    try {
        openjiuwen::Runtime runtime;
        openjiuwen::Agent agent(runtime, {
            "cpp-demo", "C++ demo", "OpenJiuwen C++ RAII lifecycle demo", "", ""
        });
        std::cout << "ABI version: " << openjiuwen_abi_version() << '\n';
        std::cout << "Agent card: " << agent.card() << '\n';
        return 0;
    } catch (const openjiuwen::Error& error) {
        std::cerr << "OpenJiuwen error " << error.code() << ": " << error.what() << '\n';
        return 1;
    }
}
