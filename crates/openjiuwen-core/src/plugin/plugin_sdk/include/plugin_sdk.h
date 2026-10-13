#ifndef TAICHU_PLUGIN_SDK_H
#define TAICHU_PLUGIN_SDK_H

#include <stdint.h>

#define TAICHU_PLUGIN_ABI_VERSION 3u

typedef enum TaichuPluginKind {
  TAICHU_PLUGIN_KIND_CONTEXT_ENGINE = 1u,
  TAICHU_PLUGIN_KIND_TOOL_SEARCH = 2u,
  TAICHU_PLUGIN_KIND_MEMORY = 3u,
} TaichuPluginKind;

typedef enum TaichuPluginStatus {
  TAICHU_PLUGIN_STATUS_OK = 0,
  TAICHU_PLUGIN_STATUS_INVALID_ARGUMENT = -1,
  TAICHU_PLUGIN_STATUS_INTERNAL_ERROR = -2,
  TAICHU_PLUGIN_STATUS_NOT_IMPLEMENTED = -3,
} TaichuPluginStatus;

typedef struct TaichuPluginMeta {
  uint32_t abi_version;
  uint32_t kind;
  const char *name;
  const char *version;
} TaichuPluginMeta;

typedef struct TaichuContextOutput {
  char *stable_prefix;
  char *mutable_part;
  char *stable_hash;
} TaichuContextOutput;

typedef struct TaichuContextEngineVTable {
  int (*compact)(void *instance, const char *input, TaichuContextOutput *out);
  int (*assemble)(void *instance, const char *input, TaichuContextOutput *out);
  int (*init)(void *instance, const char *session_id, const char *model_policy_json,
              const char *user_data_root);
  void (*dispose)(void *instance);
} TaichuContextEngineVTable;

typedef struct TaichuToolSearchVTable {
  int (*tool_search)(void *instance, const char *input, char **out);
} TaichuToolSearchVTable;

typedef struct TaichuMemoryVTable {
  int (*initialize)(void *instance, const char *user_id, const char *scope_id,
                    const char *session_id);
  int (*prefetch)(void *instance, const char *query, char **out);
  int (*sync_turn)(void *instance, const char *user_msg, const char *assistant_msg);
  int (*handle_tool_call)(void *instance, const char *tool_name,
                          const char *args_json, char **out);
  int (*tool_schemas)(void *instance, char **out);
  void (*dispose)(void *instance);
} TaichuMemoryVTable;

typedef struct TaichuPluginHandle {
  TaichuPluginMeta meta;
  void *instance;
  const void *vtable;
  void (*free_string)(char *s);
  void (*destroy)(struct TaichuPluginHandle *handle);
} TaichuPluginHandle;

typedef TaichuPluginHandle *(*TaichuPluginEntryFn)(void);

#endif /* TAICHU_PLUGIN_SDK_H */
