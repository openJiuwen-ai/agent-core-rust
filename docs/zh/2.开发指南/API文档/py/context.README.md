# context

[返回 Python 绑定总览](../py.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/context/__init__.py`，Rust `crates/ffi/py/src/context.rs`。

| 接口 | 说明 |
| --- | --- |
| [ModelContext](context/model_context.md) | 异步优先的消息读写门面 |
| `ContextEngine` | Python 门面：`create_context` / `get_context` 返回 `ModelContext` 包装对象，其余能力透传 |
| `ContextProcessor` / `ContextWindow` | 处理器与上下文窗口（Rust 类） |
| `request_usage_from_metadata` | provider cache-usage 字段提取 |

**兼容**：`RustModelContext` / `RustContextEngine` 保留原始 Rust 类；Rust 侧接收 context 参数的方法同时接受包装对象（通过 `_inner` 解包）。
