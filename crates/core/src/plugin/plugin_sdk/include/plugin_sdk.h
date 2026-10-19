#ifndef JIUWEN_PLUGIN_SDK_H
#define JIUWEN_PLUGIN_SDK_H

#include <stdint.h>

#define JIUWEN_PLUGIN_ABI_VERSION 3u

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

typedef struct JiuwenMemoryVTable {
  int (*initialize)(void *instance, const char *user_id, const char *scope_id,
                    const char *session_id);
  int (*prefetch)(void *instance, const char *query, char **out);
  int (*sync_turn)(void *instance, const char *user_msg, const char *assistant_msg);
  int (*handle_tool_call)(void *instance, const char *tool_name,
                          const char *args_json, char **out);
  int (*tool_schemas)(void *instance, char **out);
  void (*dispose)(void *instance);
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
