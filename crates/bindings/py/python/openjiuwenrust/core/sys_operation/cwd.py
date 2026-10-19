"""openjiuwenrust.core.sys_operation.cwd — get_cwd.

Pure-Python fallback: returns `os.getcwd()`. The Rust `SysOperationRuntime`
doesn't expose a cwd accessor (it resolves subprocess cwd from the card's
work_dir), and jiuwen_sa's CodeTool only passes `cwd=get_cwd()` to
`operation.code().execute_code` — which the rust bridge accepts but ignores in
favor of the card work_dir. So an `os.getcwd()` fallback is correct here.
"""
import os

__all__ = ["get_cwd"]


def get_cwd(*args, **kwargs):
    """Return the current working directory."""
    return os.getcwd()
