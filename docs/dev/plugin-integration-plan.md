# OpenJiuwen 插件机制集成方案

> 第一阶段已完成基础设施迁入。参考实现：`taichu_plugin_minimal`。

## 1. 目标与范围

### 已完成（第一阶段）

- 插件运行时模块：`crates/openjiuwen-core/src/plugin/`
- 配置：根目录 `plugin.json` + `.openjiuwen.json`
- 示例插件：根目录 `plugins/`（与 taichu 目录结构一致）
- 宿主演示：`crates/openjiuwen-core/examples/plugin_demo.rs`
- **未改动** `ReActAgent` / 内置 `ContextEngine` 调用链

### 后续阶段

- 将 `openjiuwen-core::ContextEngine` 包装为真正的 `BuiltinContextEngine`
- PyO3 / JNI 桥接
- 插件相关单元/集成测试

## 2. 目录结构

```text
jiuwen-rust/
├── plugin.json
├── .openjiuwen.json
├── build-plugin.ps1
├── plugins/
│   ├── context_engine/
│   │   ├── other/          # external cdylib
│   │   └── jiuwen/          # builtin rlib
│   └── tool_search/
│       └── jiuwen/          # external cdylib
└── crates/openjiuwen-core/
    ├── examples/plugin_demo.rs
    └── src/plugin/
        ├── plugin_sdk/      # C ABI v3
        ├── plugin_mgr/      # PluginManager
        └── builtin.rs       # Builtin* traits
```

## 3. 配置

### plugin.json（安装清单）

声明系统安装了哪些插件，不决定当前启用哪个。

### .openjiuwen.json（运行时选择）

```json
{
  "plugins": {
    "context_engine": "jiuwen",
    "tool_search": "jiuwen"
  }
}
```

## 4. 生命周期

1. 读 `plugin.json` → 合并 installs
2. `register_builtin_*()` 注册静态链入插件
3. `load_slots()` 按 `.openjiuwen.json` 激活 slot（external dlopen / builtin 校验）
4. `create_plugin_instance` / `create_builtin_instance` 创建 session 实例
5. `LoadedPlugin` Drop → dispose → destroy

## 5. 示例插件（Java 风格简化版）

| 插件 | 行为 |
|------|------|
| `context_engine` | 仅 `compact` / `assemble`：固定 prefix + 输入透传 |
| `tool_search` | 返回空 `matches` 的 JSON |

不依赖 `openjiuwen_core::context_engine` 的 ModelContext 流水线。

## 6. 验证

```powershell
cd jiuwen-rust
.\build-plugin.ps1 -Run
```

预期输出包含：

- `context_engine slot = jiuwen`（或 `.openjiuwen.json` 中配置的 alias）
- `compact.full = ...`
- `tool_search = {"plugin":"jiuwen",...}`

## 7. 与 Java 对照

| Rust | Java |
|------|------|
| `openjiuwen_core::plugin` | plugin-sdk + PluginManager |
| `plugin.json` installs | 同结构安装清单 |
| `.openjiuwen.json` | `.openjiuwen.json` plugins map |
| `examples/plugin_demo.rs` | demo-host/DemoHost.java |
| `plugin_entry()` + dlopen | jarPath + URLClassLoader |

## 8. 实现说明

- external 插件 crate 依赖 `openjiuwen-core`（`default-features = false`），仅使用 `plugin::plugin_sdk` 类型。
- workspace 内 Cargo 会统一 feature，因此未采用 `plugin-sdk` 条件编译拆分（避免与 builtin 插件冲突）。
- `plugins/` 放在仓库根目录，与 `openjiuwen-core` 平级，语义上插件是可独立分发的安装产物。

## 9. Cargo 依赖关系

- external 插件 crate 依赖 `openjiuwen-core`（`default-features = false`），正式依赖方向为 **插件 → core**。
- `jiuwen_ctx` 写在 `openjiuwen-core` 的 `[dev-dependencies]`，**仅**供 `examples/plugin_demo.rs` 静态注册 builtin；编译 py / jni 时不参与。
- external cdylib（`other_ctx`、`jiuwen_search`）需 release 预编译；`jiuwen_ctx` 无需单独 `cargo build -p jiuwen_ctx`。

用户文档见：[docs/zh/2.开发指南/插件机制/Readme.md](../zh/2.开发指南/插件机制/Readme.md)
