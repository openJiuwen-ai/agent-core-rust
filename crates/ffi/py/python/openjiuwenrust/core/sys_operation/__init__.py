"""openjiuwenrust.core.sys_operation — SysOperation bridge (block 3 tier 3).

Mirrors `openjiuwen.core.sys_operation`'s public API as jiuwen_sa uses it:

    from openjiuwenrust.core.sys_operation import (
        SysOperation, SysOperationCard, OperationMode, LocalWorkConfig,
    )

    card = SysOperationCard(mode=OperationMode.LOCAL, work_config=LocalWorkConfig(work_dir=None))
    Runner.resource_mgr.add_sys_operation(card)
    operation = Runner.resource_mgr.get_sys_operation(card.id)   # SysOperation
    result = await operation.fs().read_file(path)                 # {code, message, data:{content}}
    res = await operation.code().execute_code(code, language=, timeout=, cwd=)
    operation.mode == OperationMode.LOCAL

Everything here is bridged to the Rust core's `SysOperationRuntime` via the
`_rust` PyO3 module. The pure-Python `cwd.get_cwd` falls back to `os.getcwd()`
(the Rust runtime doesn't expose a cwd accessor, and jiuwen_sa only uses it as
the code-execution cwd, which the runtime resolves from the card's work_dir).
"""
import os

from openjiuwenrust._rust import (
    SysOperation,          # PySysOperation — wraps live SysOperationRuntime
    SysOperationCard,      # PySysOperationCard
    OperationMode,         # PyOperationMode (LOCAL / SANDBOX)
    LocalWorkConfig,       # PyLocalWorkConfig
    FsOperation,           # PyFsOperation — operation.fs()
    CodeOperation,         # PyCodeOperation — operation.code()
    ShellOperation,        # PyShellOperation — operation.shell()
    ReadFileResult,        # {code, message, data:{path, content, mode}}
    ReadFileData,
    ExecuteCodeResult,     # {code, message, data:{exit_code, stdout, stderr}}
    ExecuteCodeData,
)

__all__ = [
    "SysOperation",
    "SysOperationCard",
    "OperationMode",
    "LocalWorkConfig",
    "FsOperation",
    "CodeOperation",
    "ShellOperation",
    "ReadFileResult",
    "ReadFileData",
    "ExecuteCodeResult",
    "ExecuteCodeData",
    "get_cwd",
]


def get_cwd(*args, **kwargs):
    """Return the current working directory (os.getcwd()).

    jiuwen_sa's CodeTool passes `cwd=get_cwd()` to `operation.code().execute_code`
    when mode==LOCAL. The Rust runtime ignores the cwd kwarg (it uses the card's
    work_dir); this fallback exists for API parity so `from ...sys_operation.cwd
    import get_cwd` keeps working under the rust backend.
    """
    return os.getcwd()
