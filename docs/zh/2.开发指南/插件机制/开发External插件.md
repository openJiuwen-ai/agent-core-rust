# 开发 External 插件

External 插件编译为 **cdylib** 动态库，宿主通过 `dlopen` + `plugin_entry` 加载。适合独立分发、热插拔、跨语言（Rust / C / C++）实现的场景。

仓库内参考实现：

- `plugins/context_engine/other/` → crate `other_ctx`
- `plugins/tool_search/jiuwen/` → crate `jiuwen_search`

## Cargo.toml 模板

```toml
[package]
name = "my_ctx_plugin"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
openjiuwen-core = { path = "../../../crates/openjiuwen-core", default-features = false }
serde_json = "1"
```

要点：

- `crate-type = ["cdylib"]`：产出动态库
- 依赖 `openjiuwen-core` 时使用 `default-features = false`，仅使用 `plugin::plugin_sdk` 类型
- 将 crate 加入 workspace `members`（见根目录 `Cargo.toml`）

## 必须导出的符号

每个 external 插件 dylib **必须**导出：

```rust
#[no_mangle]
pub extern "C" fn plugin_entry() -> *mut PluginHandle { … }
```

符号名固定为 `plugin_entry`（常量 `PLUGIN_ENTRY_SYMBOL`）。宿主通过 `dlsym` 查找此符号，不存在则报 `MissingEntry` 错误。

## PluginHandle 结构

`plugin_entry` 返回的 handle 包含：

| 字段 | 说明 |
|------|------|
| `meta` | `PluginMeta`：ABI 版本、kind、name、version |
| `instance` | 插件私有状态（`*mut c_void`） |
| `vtable` | 指向 `ContextEngineVTable` 或 `ToolSearchVTable` |
| `free_string` | 释放插件分配的 C 字符串 |
| `destroy` | 销毁 instance 与 handle |

`meta.abi_version` 必须等于 `PLUGIN_ABI_VERSION`（当前为 **3**），否则宿主拒绝加载。

## Context Engine 插件

实现 `ContextEngineVTable`：

```rust
static CONTEXT_ENGINE_VTABLE: ContextEngineVTable = ContextEngineVTable {
    compact: ext_compact,
    assemble: ext_assemble,
    init: Some(ext_init),      // ABI v3：session 初始化
    dispose: None,             // 可选：session 销毁
};
```

`compact` / `assemble` 通过 `ContextOutput` 返回结构化结果：

- `stable_prefix`：缓存友好的确定性前缀（不能含时间戳 / UUID）
- `mutable_part`：按调用变化的后缀
- 完整逻辑输出 = `stable_prefix` + `mutable_part`

**内存所有权**：插件分配的每个 C 字符串，宿主拷贝后通过 `free_string` 释放。

## Tool Search 插件

实现 `ToolSearchVTable`：

```rust
static TOOL_SEARCH_VTABLE: ToolSearchVTable = ToolSearchVTable {
    tool_search: ext_tool_search,
};
```

`tool_search` 返回 JSON 字符串（如 `{"plugin":"jiuwen","matches":[]}`），同样经 `free_string` 释放。

## 完整入口示例（Context Engine）

```rust
#[no_mangle]
pub extern "C" fn plugin_entry() -> *mut PluginHandle {
    let state = Box::new(EngineState::new());
    let handle = Box::new(PluginHandle {
        meta: PluginMeta {
            abi_version: PLUGIN_ABI_VERSION,
            kind: PluginKind::ContextEngine as u32,
            name: b"other\0".as_ptr() as *const c_char,
            version: b"0.1.0\0".as_ptr() as *const c_char,
        },
        instance: Box::into_raw(state) as *mut c_void,
        vtable: &CONTEXT_ENGINE_VTABLE as *const ContextEngineVTable as *const c_void,
        free_string: ext_free_string,
        destroy: ext_destroy,
    });
    Box::into_raw(handle)
}
```

`meta.name` 必须与 `plugin.json` 中该插件的 **alias** 一致（如 `"other"`）。

## 注册到 plugin.json

```json
{
  "plugins": {
    "installs": {
      "context_engine": {
        "my_plugin": {
          "installPath": "path/to/libmy_ctx_plugin.so",
          "version": "0.1.0"
        }
      }
    }
  }
}
```

在 `.openjiuwen.json` 中启用：

```json
{
  "plugins": {
    "context_engine": "my_plugin"
  }
}
```

## 编译

external 插件需 **release** 模式预编译（demo 与 dlopen 路径约定为 `target/release/`）：

```bash
cargo build --release -p my_ctx_plugin
```

## C/C++ 插件

使用头文件 `plugin_sdk/include/plugin_sdk.h`，实现相同的 vtable 与 `plugin_entry` 导出即可。ABI 布局与 Rust `#[repr(C)]` 结构体一致。

## 常见错误

| PluginError | 原因 |
|-------------|------|
| `MissingEntry` | dylib 未导出 `plugin_entry` |
| `AbiMismatch` | `meta.abi_version` 与宿主不一致 |
| `WrongType` | `PluginKind` 与 slot 类别不匹配 |
| `UnknownInstall` | `.openjiuwen.json` 中的 alias 不在 `plugin.json` |
| `LoadLibrary` | `installPath` 不存在或架构不匹配 |
