#ifndef JIUWEN_PLUGIN_SDK_H
#define JIUWEN_PLUGIN_SDK_H

#include <stdint.h>

#define JIUWEN_PLUGIN_ABI_VERSION 4u

typedef enum JiuwenPluginKind {
  JIUWEN_PLUGIN_KIND_CONTEXT_ENGINE = 1u,
  JIUWEN_PLUGIN_KIND_TOOL_SEARCH = 2u,
  JIUWEN_PLUGIN_KIND_MEMORY = 3u,
} JiuwenPluginKind;

typedef enum JiuwenPluginStatus {
  JIUWEN_PLUGIN_STATUS_OK = 0,
  JIUWEN_PLUGIN_STATUS_INVALID_ARGUMENT = -1,
  JIUWEN_PLUGIN_STATUS_INTERNAL_ERROR = -2,
  JIUWEN_PLUGIN_STATUS_NOT_IMPLEMENTED = -3,
} JiuwenPluginStatus;

typedef struct JiuwenPluginMeta {
  uint32_t abi_version;
  uint32_t kind;
  const char *name;
  const char *version;
} JiuwenPluginMeta;

typedef struct JiuwenContextOutput {
  char *stable_prefix;
  char *mutable_part;
  char *stable_hash;
} JiuwenContextOutput;

typedef struct JiuwenContextEngineVTable {
  int (*compact)(void *instance, const char *input, JiuwenContextOutput *out);
  int (*assemble)(void *instance, const char *input, JiuwenContextOutput *out);
  int (*init)(void *instance, const char *session_id, const char *model_policy_json,
              const char *user_data_root);
  void (*dispose)(void *instance);
} JiuwenContextEngineVTable;

typedef struct JiuwenToolSearchVTable {
  int (*tool_search)(void *instance, const char *input, char **out);
} JiuwenToolSearchVTable;

/* ABI v4：插件回调宿主（host 档借宿主模型）。只能在非 tokio 工作线程上调用。 */
typedef struct JiuwenMemoryHostServices {
  void *host_ctx;
  int (*complete)(void *host_ctx, const char *request_json, char **out);
  int (*embed)(void *host_ctx, const char *request_json, char **out);
  void (*free_string)(char *s);
} JiuwenMemoryHostServices;

typedef struct JiuwenMemoryVTable {
  int (*initialize)(void *instance, const char *user_id, const char *scope_id,
                    const char *session_id);
  int (*prefetch)(void *instance, const char *query, char **out);
  int (*sync_turn)(void *instance, const char *user_msg, const char *assistant_msg);
  int (*handle_tool_call)(void *instance, const char *tool_name,
                          const char *args_json, char **out);
  int (*tool_schemas)(void *instance, char **out);
  void (*dispose)(void *instance);
  /* ABI v4 追加，均可为 NULL */
  int (*configure)(void *instance, const char *config_json,
                   const JiuwenMemoryHostServices *services);
  int (*on_turn_end)(void *instance, const char *input_json, char **out);
  int (*flush)(void *instance, const char *input_json, char **out);
} JiuwenMemoryVTable;

typedef struct JiuwenPluginHandle {
  JiuwenPluginMeta meta;
  void *instance;
  const void *vtable;
  void (*free_string)(char *s);
  void (*destroy)(struct JiuwenPluginHandle *handle);
} JiuwenPluginHandle;

typedef JiuwenPluginHandle *(*JiuwenPluginEntryFn)(void);

#endif /* JIUWEN_PLUGIN_SDK_H */
