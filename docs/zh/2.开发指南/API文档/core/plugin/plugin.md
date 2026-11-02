# openjiuwen_core::plugin

[模块总览](../plugin.README.md)

源码门面：`crates/core/src/plugin/mod.rs`。模块由 `plugin` feature 控制，包含宿主侧动态库插件管理 API 和供外部插件实现的 C ABI 类型。

## 插件管理

| API | 用途 |
| --- | --- |
| `PluginManager` | 读取配置、加载插件 slot、创建插件实例和管理生命周期 |
| `PluginConfig`、`PluginInstall`、`PluginsSection`、`OpenJiuwenConfig` | 插件安装项和宿主配置 |
| `LoadedPlugin`、`LoadedPluginLibrary` | 已加载插件实例及其动态库句柄 |
| `PluginError` | 配置、加载和调用过程中的错误 |
| `ContextEngineRef`、`ToolSearchRef`、`MemoryPluginRef`、`ContextResult` | 按插件能力调用宿主与插件间接口的数据类型 |

## 插件 ABI

`plugin` 根门面公开 `PluginHandle`、`PluginMeta`、`PluginKind`、`PluginStatus`、`ContextOutput`、`ContextEngineVTable`、`ToolSearchVTable`、`MemoryVTable`、`ModelPolicySnapshot` 和 `PLUGIN_ABI_VERSION`。具体字段与指针所有权以源码和头文件 `crates/core/src/plugin/plugin_sdk/include/plugin_sdk.h` 为准。

插件由独立动态库实现。ABI 调用涉及裸指针、函数表和跨库释放；宿主与插件必须使用一致的 ABI 版本和内存所有权约定。调整 `#[repr(C)]` 布局前应同步升级 ABI 版本，并同时更新插件 SDK 头文件及 `plugins/` 下的实现。

```rust
use openjiuwen_core::plugin::{PluginHandle, PluginKind, PLUGIN_ABI_VERSION};

fn plugin_abi_version() -> u32 {
    let _ = std::any::type_name::<PluginHandle>();
    let _ = std::any::type_name::<PluginKind>();
    PLUGIN_ABI_VERSION
}
```

`plugin_mgr` 和 `plugin_sdk` 是 crate-private 子模块；外部应用通过 `openjiuwen_core::plugin` 根门面访问类型。Rust 插件的构建和部署方式取决于目标平台的动态库格式与加载器支持。
