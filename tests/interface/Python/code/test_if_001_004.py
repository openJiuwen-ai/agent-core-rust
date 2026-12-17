"""Python/PyO3 绑定面 B1 批次：TP-IF-001 ~ TP-IF-004（IF 001~004）。

覆盖模块加载、StatusCode、L0 TaskStatus、OperationMode 四组接口用例，
每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc``
保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` 夹具与 ``harness.py`` 的期望常量；
本文件不修改 conftest/harness/pytest.ini，也不引入三方依赖。
"""

from __future__ import annotations

import importlib
from typing import Any

import pytest

from harness import L0_TASK_STATUS_VALUES, RUST_CLASSES, STATUS_CODE_VALUES

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

# 契约 §1.1 的 20 条深路径及期望符号（与 test_l0_contract.DEEP_IMPORTS 一致）。
# 元素形如 (模块路径, 期望符号元组)。
DEEP_IMPORTS: tuple = (
    ("openjiuwenrust.core.runner", ("Runner", "RunnerConfig", "CheckpointerConfig")),
    ("openjiuwenrust.core.common.exception.codes", ("StatusCode",)),
    (
        "openjiuwenrust.core.common.exception.errors",
        ("BaseError", "FrameworkError", "ValidationError", "ExecutionError", "build_error"),
    ),
    (
        "openjiuwenrust.core.foundation.llm",
        ("AssistantMessage", "ModelClientConfig", "ModelRequestConfig", "UserMessage"),
    ),
    ("openjiuwenrust.core.foundation.tool", ("Tool", "ToolCard")),
    ("openjiuwenrust.core.foundation.tool.base", ("Tool", "ToolCard")),
    ("openjiuwenrust.core.foundation.tool.function.function", ("LocalFunction",)),
    ("openjiuwenrust.core.foundation.tool.mcp.client.sse_client", ("McpServerConfig",)),
    ("openjiuwenrust.core.session.agent", ("create_agent_session",)),
    ("openjiuwenrust.core.session.stream.base", ("OutputSchema",)),
    ("openjiuwenrust.core.single_agent.agents.react_agent", ("ReActAgent", "ReActAgentConfig")),
    ("openjiuwenrust.core.single_agent.rail.base", ("AgentRail",)),
    ("openjiuwenrust.core.single_agent.schema.agent_card", ("AgentCard",)),
    (
        "openjiuwenrust.core.single_agent.schema.agent_result",
        ("AgentResult", "Artifact", "Part"),
    ),
    ("openjiuwenrust.core.controller.schema.task", ("TaskStatus",)),
    (
        "openjiuwenrust.core.sys_operation",
        (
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
        ),
    ),
    ("openjiuwenrust.core.sys_operation.cwd", ("get_cwd",)),
    ("openjiuwenrust.extensions.a2a", ("A2aClient", "A2ATransformer")),
    (
        "openjiuwenrust.extensions.a2a.a2a_server",
        ("A2AServer", "A2AInvokeHandler", "A2AStreamHandler"),
    ),
    ("openjiuwenrust.extensions.a2a.a2a_transformer", ("A2ATransformer",)),
)


def _public_classes(module: Any) -> set[str]:
    """返回模块上的公开类名集合（排除 dunder，仅保留 type 实例）。"""
    return {
        name
        for name in dir(module)
        if not name.startswith("__") and isinstance(getattr(module, name), type)
    }


def _enum_members(enum_cls: Any) -> list[str]:
    """返回 PyO3 枚举的成员名列表（排除方法与 dunder）。"""
    return [
        name
        for name in dir(enum_cls)
        if not name.startswith("_") and isinstance(getattr(enum_cls, name), enum_cls)
    ]


# ---------------------------------------------------------------------------
# TP-IF-001 模块加载
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_001",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_001() -> None:
    """PYBIND-001 正常：``openjiuwenrust._rust`` 可导入。"""
    mod = importlib.import_module("openjiuwenrust._rust")
    assert mod is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_002",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_002(rust: Any) -> None:
    """PYBIND-001 正常：公开类集合精确等于 35 项导出清单。"""
    assert _public_classes(rust) == set(RUST_CLASSES)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_003",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_003() -> None:
    """PYBIND-001 正常：20 条深路径均可导入。"""
    assert len(DEEP_IMPORTS) == 20
    failures: list[str] = []
    for module_path, _names in DEEP_IMPORTS:
        try:
            importlib.import_module(module_path)
        except Exception as exc:  # noqa: BLE001 - 收集全部失败路径
            failures.append(f"{module_path}: {exc!r}")
    assert failures == [], f"深路径导入失败: {failures}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_004",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_004() -> None:
    """PYBIND-001 正常：各深路径导出预期符号齐全。"""
    missing: list[str] = []
    for module_path, names in DEEP_IMPORTS:
        module = importlib.import_module(module_path)
        for name in names:
            if not hasattr(module, name):
                missing.append(f"{module_path}.{name}")
    assert missing == [], f"深路径符号缺失: {missing}"
    # sample: core.runner.Runner
    runner_module = importlib.import_module("openjiuwenrust.core.runner")
    assert hasattr(runner_module, "Runner")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_006",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_006() -> None:
    """PYBIND-001 正常：``core.runner`` 深路径导出 3 个符号。"""
    from openjiuwenrust.core.runner import (  # noqa: PLC0415 - 用例内导入
        CheckpointerConfig,
        Runner,
        RunnerConfig,
    )

    assert Runner is not None
    assert RunnerConfig is not None
    assert CheckpointerConfig is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_007",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_007() -> None:
    """PYBIND-001 正常：``extensions.a2a`` 导出 A2aClient/A2ATransformer。"""
    from openjiuwenrust.extensions.a2a import (  # noqa: PLC0415 - 用例内导入
        A2ATransformer,
        A2aClient,
    )

    assert A2aClient is not None
    assert A2ATransformer is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_008",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_008() -> None:
    """PYBIND-001 异常：不存在的子模块抛 ModuleNotFoundError。"""
    with pytest.raises(ModuleNotFoundError, match="openjiuwenrust._rust_xyz"):
        importlib.import_module("openjiuwenrust._rust_xyz")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_009",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_009() -> None:
    """PYBIND-001 异常：顶层包不导出类，取 AgentCard 抛 AttributeError。"""
    pkg = importlib.import_module("openjiuwenrust")
    with pytest.raises(AttributeError, match="has no attribute"):
        getattr(pkg, "AgentCard")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_005",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_005() -> None:
    """PYBIND-001 边界：顶层包仅暴露 ``__version__``，值为 0.1.0。"""
    pkg = importlib.import_module("openjiuwenrust")
    assert pkg.__version__ == "0.1.0"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_001_010",
    testpoint_ref="TP-IF-001",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_001_010(rust: Any) -> None:
    """PYBIND-001 边界：公开导出精确 35 项，无多余类。"""
    assert len(_public_classes(rust)) == 35


# ---------------------------------------------------------------------------
# TP-IF-002 StatusCode
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_001",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_001(rust: Any) -> None:
    """PYBIND-002 正常：StatusCode 枚举 16 个成员。"""
    assert len(_enum_members(rust.StatusCode)) == 16


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_002",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_002(rust: Any) -> None:
    """PYBIND-002 正常：15 个 code 与 core 一致（排除 D-01 偏差项）。"""
    consistent = {
        name: code
        for name, code in STATUS_CODE_VALUES.items()
        if name != "AGENT_CONTROLLER_RUNTIME_ERROR"
    }
    assert len(consistent) == 15
    for name, expected_code in consistent.items():
        member = getattr(rust.StatusCode, name)
        assert member.code == expected_code, f"{name}: {member.code} != {expected_code}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_003",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_003(rust: Any) -> None:
    """PYBIND-002 正常：StatusCode.SUCCESS.code == 0。"""
    assert rust.StatusCode.SUCCESS.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_004",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_004(rust: Any) -> None:
    """PYBIND-002 正常：StatusCode.ERROR.code == -1。"""
    assert rust.StatusCode.ERROR.code == -1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_005",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_005(rust: Any) -> None:
    """PYBIND-002 正常：``.name`` 为成员名（D-41 已修复）。"""
    assert rust.StatusCode.SUCCESS.name == "SUCCESS"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_006",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_006(rust: Any) -> None:
    """PYBIND-002 正常：``int()`` 可取 code，TOOL_EXECUTION_ERROR 为 182100。"""
    assert int(rust.StatusCode.TOOL_EXECUTION_ERROR) == 182100


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_007",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_007(rust: Any) -> None:
    """PYBIND-002 正常：成员可参与整数比较，SUCCESS == 0。"""
    assert rust.StatusCode.SUCCESS == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_011",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_011(rust: Any) -> None:
    """PYBIND-002 正常：成员名集合精确为 16 名。"""
    assert set(_enum_members(rust.StatusCode)) == set(STATUS_CODE_VALUES)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_008",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_008(rust: Any) -> None:
    """PYBIND-002 异常：未定义成员抛 AttributeError。"""
    with pytest.raises(AttributeError, match="NO_SUCH_MEMBER"):
        rust.StatusCode.NO_SUCH_MEMBER


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_009",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_009(rust: Any) -> None:
    """PYBIND-002 异常：枚举不可实例化，构造抛 TypeError。"""
    with pytest.raises(TypeError, match="No constructor defined"):
        rust.StatusCode()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_012",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_012(rust: Any) -> None:
    """PYBIND-002 异常：小写成员名不存在，抛 AttributeError。"""
    with pytest.raises(AttributeError, match="success"):
        rust.StatusCode.success


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_010",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_002_010(rust: Any) -> None:
    """PYBIND-002 边界：D-01 绑定面实际 code 为 120100（known-gap）。"""
    assert rust.StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR.code == 120100


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_013",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_013(rust: Any) -> None:
    """PYBIND-002 边界：``.code`` 类型为 int 且非 bool。"""
    code = rust.StatusCode.SUCCESS.code
    assert type(code) is int
    assert not isinstance(code, bool)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_002_014",
    testpoint_ref="TP-IF-002",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_002_014(rust: Any) -> None:
    """PYBIND-002 边界：SUCCESS >= 0 且 ERROR < 0。"""
    assert rust.StatusCode.SUCCESS.code >= 0
    assert rust.StatusCode.ERROR.code < 0


# ---------------------------------------------------------------------------
# TP-IF-003 L0 TaskStatus
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_001",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_001(rust: Any) -> None:
    """PYBIND-003 正常：L0 TaskStatus 枚举 6 个成员。"""
    assert len(_enum_members(rust.TaskStatus)) == 6


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_002",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_002(rust: Any) -> None:
    """PYBIND-003 正常：``.value`` 为小写 wire 字符串（逐成员）。"""
    for member_name, expected_value in L0_TASK_STATUS_VALUES.items():
        member = getattr(rust.TaskStatus, member_name)
        assert member.value == expected_value, (
            f"{member_name}: {member.value!r} != {expected_value!r}"
        )
    assert rust.TaskStatus.InputRequired.value == "input-required"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_006",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_006(rust: Any) -> None:
    """PYBIND-003 正常：TaskStatus.Submitted.value == 'submitted'。"""
    assert rust.TaskStatus.Submitted.value == "submitted"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_007",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_007(rust: Any) -> None:
    """PYBIND-003 正常：TaskStatus.Working.value == 'working'。"""
    assert rust.TaskStatus.Working.value == "working"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_008",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_008(rust: Any) -> None:
    """PYBIND-003 正常：TaskStatus.Completed.value == 'completed'。"""
    assert rust.TaskStatus.Completed.value == "completed"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_009",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_009(rust: Any) -> None:
    """PYBIND-003 正常：TaskStatus.Failed.value == 'failed'。"""
    assert rust.TaskStatus.Failed.value == "failed"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_003",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_003(rust: Any) -> None:
    """PYBIND-003 异常：未定义成员抛 AttributeError。"""
    with pytest.raises(AttributeError, match="NoSuchStatus"):
        rust.TaskStatus.NoSuchStatus


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_010",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_010(rust: Any) -> None:
    """PYBIND-003 异常：L0 无 Paused 成员，抛 AttributeError。"""
    with pytest.raises(AttributeError, match="Paused"):
        rust.TaskStatus.Paused


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_004",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_003_004(rust: Any) -> None:
    """PYBIND-003 边界：所有成员 wire 值为小写（允许连字符）。"""
    for member_name in _enum_members(rust.TaskStatus):
        value = getattr(rust.TaskStatus, member_name).value
        assert value == value.lower(), f"{member_name}: {value!r} 非小写"
        assert " " not in value, f"{member_name}: {value!r} 含空格"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_003_005",
    testpoint_ref="TP-IF-003",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_003_005(rust: Any) -> None:
    """PYBIND-003 边界：L0 与 L1 TaskStatus 不是同一类（D-27 known-gap）。"""
    l1_task_module = importlib.import_module("openjiuwenrust.core.controller.schema.task")
    assert rust.TaskStatus is not l1_task_module.TaskStatus


# ---------------------------------------------------------------------------
# TP-IF-004 OperationMode
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_004_001",
    testpoint_ref="TP-IF-004",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_004_001(rust: Any) -> None:
    """PYBIND-004 正常：LOCAL/SANDBOX 两成员可访问。"""
    assert rust.OperationMode.LOCAL is not None
    assert rust.OperationMode.SANDBOX is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_004_002",
    testpoint_ref="TP-IF-004",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_004_002(rust: Any) -> None:
    """PYBIND-004 正常：成员单例身份，``is`` 恒真。"""
    local = rust.OperationMode.LOCAL
    assert local is rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_004_003",
    testpoint_ref="TP-IF-004",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_004_003(rust: Any) -> None:
    """PYBIND-004 正常：成员无 ``.value`` 属性。"""
    assert not hasattr(rust.OperationMode.LOCAL, "value")
    assert getattr(rust.OperationMode.LOCAL, "value", None) is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_004_005",
    testpoint_ref="TP-IF-004",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_004_005(rust: Any) -> None:
    """PYBIND-004 正常：SANDBOX 成员存在。"""
    assert rust.OperationMode.SANDBOX is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_004_006",
    testpoint_ref="TP-IF-004",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_004_006(rust: Any) -> None:
    """PYBIND-004 异常：枚举不可实例化，构造抛 TypeError。"""
    with pytest.raises(TypeError, match="No constructor defined"):
        rust.OperationMode()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_004_004",
    testpoint_ref="TP-IF-004",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_004_004(rust: Any) -> None:
    """PYBIND-004 边界：枚举与字符串不相等。"""
    assert rust.OperationMode.LOCAL != "LOCAL"
