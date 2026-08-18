# 开发 Builtin 插件

Builtin 插件编译为 **rlib**，在编译期静态链入宿主，通过 Rust trait 直接调用。适合与宿主同版本发布、无需独立分发的实现。

仓库内参考实现：`plugins/context_engine/jiuwen/` → crate `jiuwen_ctx`。

## 与 External 的区别

| | External（cdylib） | Builtin（rlib） |
|---|---|---|
| 编译产物 | `.dll` / `.so` | 编入宿主 `.exe` |
| 接入 | `plugin_entry` + dlopen | `register_builtin_*()` |
| 接口 | C vtable | Rust trait |
| `plugin.json` | 需要 `installPath` | 需要 `"builtin": true` |
| Java 类比 | 独立 jar + ClassLoader | classpath 内的 `@Component` |

## Cargo.toml 模板

```toml
[package]
name = "my_builtin_ctx"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["rlib"]

[dependencies]
openjiuwen-core = { path = "../../../crates/openjiuwen-core", default-features = false }
```

Builtin 插件**不需要** `cdylib`，也**不需要**导出 `plugin_entry`。

## 实现 trait

Context Engine 插件实现 `BuiltinContextEngine`（它继承 `BuiltinPlugin`）：

```rust
use openjiuwen_core::plugin::{
    plugin_sdk::{ModelPolicySnapshot, PluginKind},
    BuiltinContextEngine, BuiltinPlugin, ContextResult,
};

pub struct MyBuiltinEngine { /* … */ }

impl BuiltinPlugin for MyBuiltinEngine {
    fn name(&self) -> &str {
        "my_builtin"   // 必须与 plugin.json alias 一致
    }

    fn kind(&self) -> PluginKind {
        PluginKind::ContextEngine
    }

    fn init(
        &self,
        session_id: &str,
        model_policy: &ModelPolicySnapshot,
        user_data_root: &Path,
    ) -> Result<(), String> {
        // 按 session 初始化状态
        Ok(())
    }

    fn dispose_session(&self, session_id: &str) -> Result<(), String> {
        // 释放 session 状态
        Ok(())
    }
}

impl BuiltinContextEngine for MyBuiltinEngine {
    fn compact(&self, session_id: &str, input: &str) -> Result<ContextResult, String> {
        Ok(ContextResult {
            stable_prefix: "[my/compact] ".into(),
            mutable_part: input.to_string(),
            stable_hash: None,
        })
    }

    fn assemble(&self, session_id: &str, input: &str) -> Result<ContextResult, String> {
        Ok(ContextResult {
            stable_prefix: "[my/assemble] ".into(),
            mutable_part: input.to_string(),
            stable_hash: None,
        })
    }
}

pub fn create_my_builtin() -> MyBuiltinEngine {
    MyBuiltinEngine::new()
}
```

Tool Search 插件实现 `BuiltinToolSearch`，提供 `tool_search(session_id, query)` 方法。

## 注册到宿主

Builtin 插件**不会**被 dlopen，宿主必须在 `load_slots` 之前显式注册：

```rust
use std::sync::Arc;

manager.register_builtin_context_engine(Arc::new(create_my_builtin()));
// 或
manager.register_builtin_tool_search(Arc::new(create_my_tool_search()));
```

`plugin.json` 中声明（无 `installPath`）：

```json
{
  "plugins": {
    "installs": {
      "context_engine": {
        "my_builtin": {
          "version": "0.1.0",
          "builtin": true
        }
      }
    }
  }
}
```

`.openjiuwen.json` 中启用：

```json
{
  "plugins": {
    "context_engine": "my_builtin"
  }
}
```

## 创建实例

Builtin slot 使用 `create_builtin_instance`，而非 `create_plugin_instance`：

```rust
let instance = manager.create_builtin_instance(
    "context_engine",
    session_id,
    &model_policy,
    &user_data_root,
)?;
let engine = instance.as_context_engine().ok_or("not a context engine")?;
let result = engine.compact(session_id, "hello")?;
```

对 external slot 误用 `create_builtin_instance`（或反之）会返回 `BuiltinSlot` / `ExternalSlot` 错误。

## dev-dependencies 与 demo

`jiuwen_ctx` 在 `openjiuwen-core/Cargo.toml` 中声明为 **dev-dependency**：

```toml
[dev-dependencies]
jiuwen_ctx = { path = "../../plugins/context_engine/jiuwen" }
```

原因：

1. `examples/plugin_demo.rs` 需要 `create_jiuwen_builtin()` 演示 builtin 注册
2. 避免 core **正式依赖**插件 crate（插件应依赖 core，而非反向）
3. 编译 py / jni 产物时**不会**拉入 `jiuwen_ctx`

若你的宿主程序也需要静态链入 builtin 插件，在**宿主 crate** 的 `[dependencies]`（而非 core 的 dev-dependencies）中声明插件 crate，并在启动时调用 `register_builtin_*`。

## 并发模型参考

`jiuwen_ctx` 使用 `RwLock<HashMap<session_id, Mutex<State>>>`：

- 外层 `RwLock` ≈ `ConcurrentHashMap<String, SessionState>`
- 内层 `Mutex` ≈ 单个 session 内的 `synchronized`

按实际业务选择锁粒度；trait 要求实现 `Send + Sync`。
