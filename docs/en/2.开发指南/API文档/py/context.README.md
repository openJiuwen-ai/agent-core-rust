# context

[Back to the Python binding overview](../py.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/context/__init__.py`, Rust `crates/ffi/py/src/context.rs`.

| API | Purpose |
| --- | --- |
| [ModelContext](context/model_context.md) | Async-first message read/write facade |
| `ContextEngine` | Python facade: `create_context` / `get_context` return `ModelContext` wrappers, everything else is delegated |
| `ContextProcessor` / `ContextWindow` | Processor and context window (Rust classes) |
| `request_usage_from_metadata` | Provider cache-usage field extraction |

**Compatibility**: `RustModelContext` / `RustContextEngine` keep the original Rust classes; Rust methods that take a context argument also accept the wrapper (unwrapped through `_inner`).
