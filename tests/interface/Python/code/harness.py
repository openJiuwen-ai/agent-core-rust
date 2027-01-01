"""Python/PyO3 面测试 harness 的公共断言与常量。

用法：
    from harness import RUST_CLASSES, assert_op_ok, loads

约束：
- 只依赖标准库 + pytest；不引入新的三方依赖。
- 不对生产代码做任何假设性修补；失败即为待确认发现。
"""

from __future__ import annotations

import json
from contextlib import contextmanager
from typing import Any, Iterable, Iterator

# `openjiuwenrust._rust` 的完整导出清单（35 个类/枚举）。
# 来源：crates/ffi/py/src/lib.rs `#[pymodule] fn _rust`。
RUST_CLASSES: tuple[str, ...] = (
    "StatusCode",
    "TaskStatus",
    "OperationMode",
    "BaseCard",
    "AgentCard",
    "ToolCard",
    "ToolInfo",
    "ModelClientConfig",
    "ModelRequestConfig",
    "OutputSchema",
    "SysOperationCard",
    "LocalWorkConfig",
    "SysOperation",
    "FsOperation",
    "CodeOperation",
    "ShellOperation",
    "ReadFileResult",
    "ReadFileData",
    "ExecuteCodeResult",
    "ExecuteCodeData",
    "ReActAgentConfig",
    "ReActAgent",
    "AbilityManager",
    "CallbackTool",
    "McpClient",
    "A2aClient",
    "_A2aEventIterator",
    "A2aServer",
    "Runner",
    "ResourceMgr",
    "CheckpointerConfig",
    "RunnerConfig",
    "_StreamIterator",
    "UserMessage",
    "AssistantMessage",
)

# L0 TaskStatus 的 wire 值（契约 §3.1.2）。
L0_TASK_STATUS_VALUES: dict[str, str] = {
    "Submitted": "submitted",
    "Working": "working",
    "InputRequired": "input-required",
    "Completed": "completed",
    "Canceled": "canceled",
    "Failed": "failed",
}

# L1 TaskStatus 的 wire 值（契约 §3.1.3）。
L1_TASK_STATUS_VALUES: dict[str, str] = {
    "SUBMITTED": "submitted",
    "WORKING": "working",
    "PAUSED": "paused",
    "INPUT_REQUIRED": "input-required",
    "COMPLETED": "completed",
    "CANCELED": "canceled",
    "FAILED": "failed",
    "WAITING": "waiting",
    "UNKNOWN": "unknown",
}

# L0 StatusCode 的成员与 code（契约 §3.1.1）。
STATUS_CODE_VALUES: dict[str, int] = {
    "SUCCESS": 0,
    "ERROR": -1,
    "AGENT_CONTROLLER_RUNTIME_ERROR": 120100,
    "AGENT_TOOL_NOT_FOUND": 120200,
    "MODEL_SERVICE_CONFIG_ERROR": 181000,
    "MODEL_PROVIDER_INVALID": 181001,
    "MODEL_CALL_FAILED": 181002,
    "TOOL_CARD_INVALID": 182000,
    "TOOL_EXECUTION_ERROR": 182100,
    "TOOL_STREAM_NOT_SUPPORTED": 182010,
    "TOOL_MCP_EXECUTION_ERROR": 182301,
    "CONFIG_ERROR": 188000,
    "PARAM_ERROR": 188001,
    "SESSION_ERROR": 190000,
    "SESSION_NOT_FOUND_ERROR": 190001,
    "SYS_OPERATION_ERROR": 199000,
}


def loads(raw: str) -> Any:
    """解析“返回 JSON 字符串”类接口的返回值。"""
    assert isinstance(raw, str), f"expected str, got {type(raw)!r}"
    return json.loads(raw)


@contextmanager
def expect_exc(exc_type: type[BaseException], match: str | None = None) -> Iterator[None]:
    """断言代码块抛出指定异常（可匹配文本片段）。"""
    try:
        yield
    except exc_type as exc:  # noqa: PERF203 - 测试辅助
        if match is not None:
            assert match in str(exc), f"expected {match!r} in {exc!r}"
    else:
        raise AssertionError(f"expected {exc_type.__name__}, nothing raised")


def assert_op_ok(result: Any) -> None:
    """系统操作结果对象的成功断言（ReadFileResult / ExecuteCodeResult）。"""
    assert result.code == 0, f"expected code=0, got {result.code}: {result.message}"
    assert result.message == "success"
    assert result.data is not None


def assert_op_error(result: Any, code: int = 199000) -> None:
    """系统操作结果对象的失败断言。"""
    assert result.code == code, f"expected code={code}, got {result.code}"
    assert result.data is None


def missing_exports(names: Iterable[str], module: Any) -> list[str]:
    """返回 module 上缺失的导出名。"""
    return [name for name in names if not hasattr(module, name)]


def assert_raises_code(
    exc_type: type[BaseException],
    text: str,
    fn,
    *args,
    **kwargs,
):
    """统一断言：异常类型 + 关键文本片段（不要求完整消息一致）。"""
    try:
        fn(*args, **kwargs)
    except exc_type as exc:
        assert text in str(exc), f"expected {text!r} in {exc!r}"
        return exc
    raise AssertionError(f"expected {exc_type.__name__} containing {text!r}, nothing raised")
