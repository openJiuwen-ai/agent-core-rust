# 插件机制

OpenJiuwen Rust 提供可插拔的 **Context Engine** 与 **Tool Search** 能力。宿主通过 `PluginManager` 按配置加载插件，在运行时选择具体实现，而无需修改 Agent 核心代码。

本章面向 Rust 原生集成场景。Java 侧已有独立的 `openjiuwen_java_plugin` 体系；Rust 插件机制在配置格式与生命周期上与 Java 对齐，便于跨语言对照。

## 当前阶段说明

**第一阶段（已完成）** 已迁入插件运行时基础设施：

- 运行时模块：`crates/openjiuwen-core/src/plugin/`
- 配置文件：仓库根目录 `plugin.json` + `.openjiuwen.json`
- 示例插件：仓库根目录 `plugins/`
- 宿主演示：`crates/openjiuwen-core/examples/plugin_demo.rs`

**尚未接入**：`ReActAgent` / 内置 `ContextEngine` 的正式调用链、PyO3 / JNI 桥接。调试 core 与 jni 时**不需要**编译插件 crate。

参考实现仓库：`taichu_plugin_minimal`。

## 文档索引

| 文档 | 说明 |
|------|------|
| [架构与生命周期](架构与生命周期.md) | 模块划分、Builtin / External 两种形态、五阶段生命周期 |
| [配置说明](配置说明.md) | `plugin.json` 安装清单与 `.openjiuwen.json` 运行时选择 |
| [开发 External 插件](开发External插件.md) | 基于 C ABI v3 的 cdylib 动态库插件 |
| [开发 Builtin 插件](开发Builtin插件.md) | 静态链入宿主的 rlib 插件 |
| [编译与验证](编译与验证.md) | 最小编译命令、增量编译、`dev-dependencies` 说明 |

## 快速验证

在仓库根目录执行：

```powershell
.\build-plugin.ps1 -Run
```

或手动：

```bash
# 1. 预编译 external 插件（release cdylib，供 dlopen）
cargo build --release -p other_ctx -p jiuwen_search

# 2. 运行宿主演示（jiuwen_ctx 由 dev-dependencies 自动编译，无需单独 -p）
cargo run --release -p openjiuwen-core --example plugin_demo -- .
```

预期输出包含：

- `context_engine slot = jiuwen`（或 `.openjiuwen.json` 中配置的 alias）
- `compact.full = ...`
- `tool_search = {"plugin":"jiuwen",...}`

## 目录结构

```text
jiuwen-rust/
├── plugin.json                 # 安装清单：系统安装了哪些插件
├── .openjiuwen.json            # 运行时选择：当前启用哪个 alias
├── build-plugin.ps1            # 一键构建 external 插件并可选运行 demo
├── plugins/
│   ├── context_engine/
│   │   ├── other/             # external cdylib（other_ctx）
│   │   └── jiuwen/             # builtin rlib（jiuwen_ctx）
│   └── tool_search/
│       └── jiuwen/             # external cdylib（jiuwen_search）
└── crates/openjiuwen-core/
    ├── Cargo.toml              # dev-dependencies: jiuwen_ctx（仅 demo 用）
    ├── examples/plugin_demo.rs
    └── src/plugin/
        ├── plugin_sdk/         # C ABI v3 契约
        ├── plugin_mgr/         # PluginManager 加载与管理
        └── builtin.rs          # Builtin* trait 定义
```

## 两种插件形态一览

| | External（cdylib） | Builtin（rlib） |
|---|---|---|
| 代表 crate | `other_ctx`、`jiuwen_search` | `jiuwen_ctx` |
| 编译产物 | `.dll` / `.so` / `.dylib` | 静态编入宿主可执行文件 |
| 接入方式 | `plugin_entry` + dlopen | `register_builtin_context_engine()` |
| 接口形式 | C vtable（`plugin_sdk`） | Rust trait（`BuiltinContextEngine` 等） |
| Java 类比 | 独立 jar + ClassLoader | classpath 内的 `@Component` |
| 是否需要预编译 | 是（release cdylib） | 否（由 Cargo 在跑 demo 时自动处理） |

## 与 Java 对照

| Rust | Java |
|------|------|
| `openjiuwen_core::plugin` | plugin-sdk + PluginManager |
| `plugin.json` installs | 同结构安装清单 |
| `.openjiuwen.json` plugins map | `.openjiuwen.json` |
| `examples/plugin_demo.rs` | demo-host / DemoHost.java |
| `plugin_entry()` + dlopen | jarPath + URLClassLoader |
