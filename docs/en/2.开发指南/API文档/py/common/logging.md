# Logging

[Module overview](../common.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/common/__init__.py` (Rust: `crates/ffi/py/src/common.rs`, `crates/ffi/py/src/lib.rs`).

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

- `*args` are applied with `%` formatting (a failed format keeps the original text and appends the args);
- `exc_info` (`True` / exception instance / 3-tuple) appends the traceback to the message;
- `exception()` logs at ERROR with the current exception;
- Python records go only to the configured handlers. Once the Rust backend is active, configuration changes also synchronize its log level.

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

- `get_logger` provides **same-name caching (`is` semantics)**; the core `Logger` is stateless and would otherwise create a new value each call;
- `reset()` closes the handlers and clears the cache. Previously obtained loggers route subsequent writes to the current logger of the same name.
- the Rust logging backend is **not installed by default**: importing the package prints no banner and does not enable debug logging. To turn it on, either set `RUST_LOG` (e.g. `RUST_LOG=info`) so import installs the backend, or call `LogManager.initialize()` explicitly. Until then Rust-side logs are dropped silently (Python `logging` / rail warnings are unaffected).

## llm_logger

```python
from openjiuwen_py.common import llm_logger

llm_logger.info("...")   # lazy: resolves to LogManager.get_logger("llm") on first use
```

## Log configuration snapshot (`log_config`)

```python
from openjiuwen_py.common.log_config import (
    configure_log,
    configure_log_config,
    get_log_config_snapshot,
)
# Also available from openjiuwen_py.common.logging.log_config
```

- `configure_log_config(config_dict)` merges the configuration snapshot and resets the cache. The next write creates handlers with the new settings.
- `get_log_config_snapshot()`: returns a deep copy of the current logging configuration snapshot (with integer stdlib log levels);
- `Logger` supports `add_handler` / `remove_handler` / `add_filter` / `remove_filter` / `reconfigure` / `set_level` / `get_config`, backed by Python stdlib `logging` (resolving `sys.stdout` / `sys.stderr` dynamically for `pytest capsys` compatibility, supporting both `backend="default"` and `backend="loguru"` with zero extra third-party dependencies).
