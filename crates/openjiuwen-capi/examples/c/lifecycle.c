#include <openjiuwen/openjiuwen.h>

#include <stdio.h>
#include <string.h>

static openjiuwen_string_view string_view(const char* value) {
    openjiuwen_string_view result;
    result.data = (const uint8_t*)value;
    result.size = strlen(value);
    return result;
}

static void print_error(const openjiuwen_error* error) {
    if (error->message.data != NULL) {
        fprintf(stderr, "%.*s\n", (int)error->message.size, error->message.data);
    }
}

int main(void) {
    openjiuwen_error error = {0};
    openjiuwen_runtime* runtime = NULL;
    openjiuwen_runtime_options runtime_options = {
        sizeof(openjiuwen_runtime_options), 0
    };
    if (openjiuwen_runtime_new(&runtime_options, &runtime, &error) != OPENJIUWEN_STATUS_OK ||
        openjiuwen_runtime_start(runtime, &error) != OPENJIUWEN_STATUS_OK) {
        print_error(&error);
        openjiuwen_error_free(&error);
        return 1;
    }

    openjiuwen_agent_card card = {0};
    card.struct_size = sizeof(card);
    card.id = string_view("c-demo");
    card.name = string_view("C demo");
    card.description = string_view("OpenJiuwen C ABI lifecycle demo");

    openjiuwen_react_agent* agent = NULL;
    if (openjiuwen_react_agent_new(runtime, &card, &agent, &error) != OPENJIUWEN_STATUS_OK) {
        print_error(&error);
        openjiuwen_error_free(&error);
        openjiuwen_runtime_free(runtime);
        return 1;
    }

    openjiuwen_owned_json card_json = {0};
    if (openjiuwen_react_agent_card(agent, &card_json, &error) == OPENJIUWEN_STATUS_OK) {
        printf("ABI version: %u\n", openjiuwen_abi_version());
        printf("Agent card: %.*s\n", (int)card_json.size, card_json.data);
    } else {
        print_error(&error);
    }

    openjiuwen_owned_json_free(&card_json);
    openjiuwen_error_free(&error);
    openjiuwen_react_agent_free(agent);
    openjiuwen_runtime_stop(runtime);
    openjiuwen_runtime_free(runtime);
    return 0;
}
