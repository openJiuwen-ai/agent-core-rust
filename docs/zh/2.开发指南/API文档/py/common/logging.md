# 日志

[模块总览](../common.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/common/__init__.py`（Rust：`crates/ffi/py/src/common.rs`、`crates/ffi/py/src/lib.rs`）。

## Logger

```python
class Logger:
    @property
    def target(self) -> str: ...
    def debug(self, msg, *args, **kwargs) -> None: ...
    def info(self, msg, *args, **kwargs) -> None: ...
    def warning(self, msg, *args, **kwargs) -> None: ...
    def error(self, msg, *args, **kwargs) -> None: ...
    def critical(self, msg, *args, **kwargs) -> None: ...
    def log(self, level, msg, *args, **kwargs) -> None: ...
    def exception(self, msg="", *args, exc_info=True, **kwargs) -> None: ...
    def set_level(self, level) -> None: ...
    def get_config(self): ...
```

- `*args` 按 `%` 格式化（格式化失败时保留原文并附参数）；
- `exc_info`（`True` / 异常实例 / 三元组）会把 traceback 附到消息尾部；
- `exception()` 按 ERROR 记录并附带当前异常；
- Python 日志只经配置的 handler 输出。启用 Rust 日志后端后，配置更新会同步 Rust 日志级别。

## LogManager

```python
class LogManager:
    @classmethod
    def initialize(cls) -> None: ...
    @classmethod
    def get_logger(cls, log_type: str) -> Logger: ...
    @classmethod
    def set_max_level(cls, level) -> None: ...
    @classmethod
    def reset(cls) -> None: ...
```

- `get_logger` 提供**同名缓存（`is` 语义）**；core 的 `Logger` 是无状态的，每次都会新建；
- `reset()` 关闭现有 handler 并清空缓存。已持有的 Logger 后续写入时会转到当前同名 Logger。
- **Rust 日志后端默认不安装**：库导入不往 stderr 打横幅、也不默认开 debug。需要 Rust 侧日志时二选一：
  设 `RUST_LOG`（例如 `RUST_LOG=info`，导入时安装后端）或显式调用 `LogManager.initialize()`。
  未安装时 Rust 侧日志被静默丢弃（Python 侧 `logging` / rail 警告不受影响）。

## llm_logger

```python
from openjiuwen_py.common import llm_logger

llm_logger.info("...")   # 惰性：首次使用时才解析为 LogManager.get_logger("llm")
```

## 日志配置快照（`log_config`）

```python
from openjiuwen_py.common.log_config import (
    configure_log,
    configure_log_config,
    get_log_config_snapshot,
)
# 也支持 from openjiuwen_py.common.logging.log_config import ...
```

- `configure_log_config(config_dict)` 合并配置快照并重置缓存，下次写日志时按新配置创建 handler。
- `get_log_config_snapshot()`：返回当前日志配置快照的深拷贝（含整型标准库日志级别）；
- `Logger` 支持 `add_handler` / `remove_handler` / `add_filter` / `remove_filter` / `reconfigure` / `set_level` / `get_config`，底层基于 Python 标准库 `logging`（动态解析 `sys.stdout` / `sys.stderr`，兼容 `pytest capsys`，同时兼容 `backend="default"` 与 `backend="loguru"`，不新增三方依赖）。
