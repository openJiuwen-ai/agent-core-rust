# openjiuwen_py.single_agent.AbortError

[Module overview](../single_agent.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`.

## Signature

```python
class AbortError(BaseError):
    def __init__(self, reason: str = "", *, cause: BaseException | None = None, details: Any = None, is_error: bool = True) -> None: ...
    reason: str
    cause: BaseException | None
    details: Any
    is_error: bool
    code: int
    def to_dict(self) -> dict: ...
    def to_json(self) -> str: ...
```

Both dispatchers recognize this class and the loaded `openjiuwen.core.runner.callback.errors.AbortError` class. The Python manager stops dispatch and raises the cause or the original exception. The core manager stops dispatch and returns error details in `callback_error`.

**Core-driven path**: the bridge converts `cause` (or itself) into a core `BaseError` and keeps the type, message, traceback and exception id under `details.python_exception`; Python can retrieve the original object with `openjiuwen_py._rust.take_python_exception(id)`.

The string representation is `[110600] callback execution aborted: <reason>`. The `reason` attribute retains the original text.

`is_error=False` identifies an expected interruption and still stops dispatch. The code is `110600` and the status name is `CALLBACK_EXECUTION_ABORTED`. Both `to_dict()` and `to_json()` contain `code`, `status`, `message`, `raw_message`, `params` and `details`. The original reason is in `params["reason"]`. The exception object stays on `cause`. The binding and native SDK define separate Python exception classes.
