# openjiuwen_core::plugin

[Module overview](../plugin.README.md)

Source facade: `crates/core/src/plugin/mod.rs`. The module is gated by `plugin` and contains host-side dynamic library management APIs plus C ABI types for external plugin implementations.

| API | Purpose |
| --- | --- |
| `PluginManager` | Read configuration, load plugin slots, create instances, and manage lifecycle |
| `PluginConfig`, `PluginInstall`, `PluginsSection`, `OpenJiuwenConfig` | Plugin installation entries and host configuration |
| `LoadedPlugin`, `LoadedPluginLibrary` | Loaded plugin instance and library handle |
| `PluginError` | Configuration, loading, and invocation errors |
| `ContextEngineRef`, `ToolSearchRef`, `MemoryPluginRef`, `ContextResult` | Data types for host/plugin capability calls |

## Plugin ABI

The root facade exports `PluginHandle`, `PluginMeta`, `PluginKind`, `PluginStatus`, `ContextOutput`, `ContextEngineVTable`, `ToolSearchVTable`, `MemoryVTable`, `ModelPolicySnapshot`, and `PLUGIN_ABI_VERSION`. Field layout and pointer ownership are defined by the source and `crates/core/src/plugin/plugin_sdk/include/plugin_sdk.h`.

Plugins are independent dynamic libraries. ABI calls involve raw pointers, function tables, and cross-library deallocation. Host and plugin must agree on ABI version and memory ownership. When changing a `#[repr(C)]` layout, update the ABI version, SDK header, and implementations under `plugins/` together.

```rust
use openjiuwen_core::plugin::{PluginHandle, PluginKind, PLUGIN_ABI_VERSION};

fn plugin_abi_version() -> u32 {
    let _ = std::any::type_name::<PluginHandle>();
    let _ = std::any::type_name::<PluginKind>();
    PLUGIN_ABI_VERSION
}
```

`plugin_mgr` and `plugin_sdk` are crate-private modules. External applications use the root `openjiuwen_core::plugin` facade. Build and deployment depend on the target platform's dynamic library format and loader support.
