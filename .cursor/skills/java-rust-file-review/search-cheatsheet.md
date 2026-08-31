# 搜索速查

## Java → Rust 路径映射（Review B）

| Java（相对 duplexagent/） | Rust（相对 duplexagent/） |
|---------------------------|---------------------------|
| `async/` | `async_tasks/` |
| `async/api/` | `async_tasks/api/` |
| `async/runner/` | `async_tasks/runner/` |
| `async/tool/` | `async_tasks/tool/` |
| `async/progress/` | `async_tasks/progress/` |
| `async/input/` | `async_tasks/input/` |
| `async/rails/` | `async_tasks/` 下 rails 或邻近 mod（以实际为准） |
| `async/client/` | `async_tasks/client/` |
| `delegation/` | `delegation/` |
| `matcher/` | `matcher/` |
| `matcher/coordinator/` | `matcher/coordinator/` |
| `schema/` | `schema/` |

命名：`FooBarBaz.java` → `foo_bar_baz.rs`（偶尔缩写或合并进 `mod.rs`）。

## 三仓并行 grep 模板

假设类名 `McpAsyncTaskContext`：

```text
# 1) BBP 调用方
rg -n "McpAsyncTaskContext" openjiuwen_extension openjiuwen_demo

# 2) Rust core
rg -n "McpAsyncTaskContext|mcp_async_task_context" crates/openjiuwen-core

# 3) JNI Java + 桥
rg -n "McpAsyncTaskContext|JniMcpAsync" crates/openjiuwen-jni
```

Windows PowerShell 下用工具 Grep，路径分别指向两个 workspace。

## 对外 vs 非对外（快速信号）

**对外倾向：**

- Demo / `openjiuwen_demo` 直接 import
- `public` API 被其它包稳定依赖
- 存在对称 `Jni*` 控制面（cancel、invoke、stream）

**非对外倾向：**

- 仅同包引用
- `*Keys` / `*Payload` / package-private helper
- 注释写 `Mirrors Java` 且无 Java native 方法

## 常见 JNI 门脸（不必每个类都有）

| Java 门脸 | 用途 |
|-----------|------|
| `JniDuplexReActAgent` | 全双工入口 |
| `JniMcpClient` | MCP |
| `JniMcpAsyncTaskOps` | async cancel/refresh |
| `Jni*Adapter` / callback bridges | Java 实现回调进 Rust trait |

内部类能被上述入口间接用到即可，**不要求** 1 Java 类 : 1 JNI 文件。

## 「JNI 应下沉 core」信号

- `openjiuwen-jni/src` 里函数只是 `openjiuwen_core::...` 的薄包装，且 **没有** `JNIEnv` 回调、GlobalRef、Java 接口实现
- 同名逻辑在 core 已完整，Java 侧无调用方
- 为「单元测试方便」加的 native，活路径不经过

## 必要/非必要启发式

| 信号 | 倾向 |
|------|------|
| `async/api/*` 仍被编译依赖 | keep（contract），即使 impl 已删 |
| inventory 写明 Java impl deleted | 实现类可 drop；保留契约 |
| `*Formatter` 接口 + Default 实现 | 接口 keep；Default 看是否仍注入 |
| 零引用 + 无 Rust mirror | unclear→再全仓搜一次→才 drop |
