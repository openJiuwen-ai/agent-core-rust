# Builtin 插件（已不支持）

当前版本的 `PluginManager` 只支持 external（cdylib）动态库插件，不再提供 Builtin（rlib）插件形态。

- 公开门面中没有 `BuiltinContextEngine`、`BuiltinPlugin`、`BuiltinToolSearch` 等 trait，也没有 `register_builtin_context_engine` / `register_builtin_tool_search` / `create_builtin_instance` 接口。
- `plugin.json` 中 `"builtin": true` 的安装项仍可被解析，但在 `PluginManager::load_slots` 激活 slot 时会返回 `PluginError::UnsupportedBuiltin`。
- 文档旧版提到的 `plugins/context_engine/jiuwen/`、`jiuwen_ctx` crate 以及 `openjiuwen-core` 的 `jiuwen_ctx` dev-dependency 已不存在。
- 原 `crates/core/src/plugin/plugin_mgr/builtin.rs` 也已删除；`plugin_sdk` 与 `plugin_mgr` 是当前仅有的两个实现模块。

如果需要扩展 Context Engine、Tool Search 或 Memory，请改为实现并加载 external 插件，参见[开发 External 插件](开发External插件.md)。如果业务只需要静态链接 Rust 代码，可以直接在自己的宿主 crate 中依赖 `openjiuwen-core` 并使用其公开类型，不需要经过插件机制。
