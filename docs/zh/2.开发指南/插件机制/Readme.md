# 插件机制

OpenJiuwen Rust 目前通过 external 动态库插件扩展 Context Engine、Tool Search 和 Memory 能力。宿主使用 `PluginManager` 读取配置、激活 slot、创建 session 级实例，再按 slot 取得对应调用视图。插件不是独立进程，Agent 与 Context 的执行仍由宿主编排。

当前只支持 external（cdylib）插件。`plugin.json` 中 `"builtin": true` 的安装项会被拒绝并返回 `PluginError::UnsupportedBuiltin`，公开门面中也不再提供 `BuiltinContextEngine` 等静态链入接口；详见 [Builtin 插件（已不支持）](开发Builtin插件.md)。

## 当前状态

- 运行时模块：`crates/core/src/plugin/`
- 配置文件：仓库根目录 `plugin.json` + `.openjiuwen.json`
- 示例插件：`plugins/context/other/`（crate `other_ctx`）与 `plugins/memory/jiuwen/`（crate `jiuwen_memory`）
- 宿主演示：`crates/core/examples/plugin_demo.rs`
- `memory` slot 已接入 `memory-external` 的 `PluginMemoryProvider`；Context Engine 与 Tool Search 的调用由宿主通过公开 API 自行装配。

## 文档索引

| 文档 | 说明 |
|------|------|
| [架构与生命周期](架构与生命周期.md) | 模块划分、slot 类别与五阶段生命周期 |
| [配置说明](配置说明.md) | `plugin.json` 安装清单与 `.openjiuwen.json` 运行时选择 |
| [开发 External 插件](开发External插件.md) | 基于 C ABI v4 的 cdylib 动态库插件 |
| [Builtin 插件（已不支持）](开发Builtin插件.md) | Builtin 形态已移除，改用 external 插件 |
| [编译与验证](编译与验证.md) | 最小编译命令、增量编译与 plugin_demo 验证 |

## 快速验证

在仓库根目录执行：

```bash
# 1. 预编译 external 插件（release cdylib，供 dlopen）。
#    根目录 .openjiuwen.json 同时启用了 context_engine 与 memory 两个 slot。
cargo build --release -p other_ctx -p jiuwen_memory

# 2. 运行宿主演示。
cargo run --release -p openjiuwen-core --example plugin_demo -- .
```

预期输出包含：

- `context_engine slot = other`
- `compact.stable_prefix = [openjiuwen/compact v1] `

`plugin_demo` 会把 `plugin.json` 中两个示例插件的 `installPath` 改写为 workspace `target/release/` 下的平台动态库，然后加载两个 slot，只创建并调用 `context_engine` 实例。

## 目录结构

```text
.
├── plugin.json                 # 安装清单：系统安装了哪些插件
├── .openjiuwen.json            # 运行时选择：当前启用哪个 alias
├── plugins/
│   ├── context/other/          # external cdylib（other_ctx）
│   └── memory/jiuwen/          # external cdylib（jiuwen_memory）
└── crates/core/
    ├── examples/plugin_demo.rs
    └── src/plugin/
        ├── plugin_sdk/         # C ABI v4 契约与 include/plugin_sdk.h
        └── plugin_mgr/         # PluginManager 加载与管理
```

## 插件形态

当前仅支持 external（cdylib）形态：插件导出 `plugin_entry`，宿主通过 `PluginManager` 的 dlopen 流程加载，并使用 `PluginHandle` / vtable 调用。Builtin（rlib）形态及相关 trait 已从代码中移除，不再支持。新插件请参考[开发 External 插件](开发External插件.md)。

| | External（cdylib） |
|---|---|
| 代表 crate | `other_ctx`、`jiuwen_memory` |
| 编译产物 | `.dll` / `.so` / `.dylib` |
| 接入方式 | `plugin_entry` + dlopen |
| 接口形式 | C vtable（`openjiuwen_core::plugin` 根导出的类型） |
| Java 类比 | 独立 jar + ClassLoader |
| 是否需要预编译 | 是（release cdylib） |

## 与 Java 对照

| Rust | Java |
|------|------|
| `openjiuwen_core::plugin` | plugin-sdk + PluginManager |
| `plugin.json` installs | 同结构安装清单 |
| `.openjiuwen.json` plugins map | `.openjiuwen.json` |
| `examples/plugin_demo.rs` | demo-host / DemoHost.java |
| `plugin_entry()` + dlopen | jarPath + URLClassLoader |
