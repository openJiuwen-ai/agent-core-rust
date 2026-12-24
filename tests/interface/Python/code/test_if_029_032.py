"""Python/PyO3 绑定面 B8 批次：TP-IF-029 ~ TP-IF-032（IF 029~032，共 84 条）。

覆盖 CheckpointerConfig/RunnerConfig（L0）、Runner facade（L1）、BaseError/build_error、
Tool/LocalFunction 四组接口用例。每条用例对应一个 ``test_<tc_id 小写>`` 函数，
并通过 ``@pytest.mark.tc`` 保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` 夹具；本文件不修改 conftest/harness/pytest.ini，
也不引入三方依赖。纯 Python 模块（异常、工具基类、Runner facade）依赖 ``_rust``，
故在用例内延迟导入，避免未构建时收集期失败。
"""

from __future__ import annotations

import inspect
from typing import Any

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"


def _errors_module() -> Any:
    """延迟导入纯 Python 异常模块（其依赖 ``_rust`` 的 StatusCode）。"""
    from openjiuwenrust.core.common.exception import errors

    return errors


def _runner_module() -> Any:
    """延迟导入 Runner facade 模块（CheckpointerConfig/RunnerConfig/Runner）。"""
    from openjiuwenrust.core import runner

    return runner


def _tool_types() -> tuple[Any, Any]:
    """延迟导入工具基类与本地方案类型 (Tool, LocalFunction)。"""
    from openjiuwenrust.core.foundation.tool.base import Tool
    from openjiuwenrust.core.foundation.tool.function.function import LocalFunction

    return Tool, LocalFunction


# ---------------------------------------------------------------------------
# TP-IF-029 CheckpointerConfig / RunnerConfig（L0）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_001",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_001(rust: Any) -> None:
    """PYBIND-029 正常：CheckpointerConfig 默认 type_ 为 in_memory。"""
    assert rust.CheckpointerConfig().type_ == "in_memory"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_002",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_002(rust: Any) -> None:
    """PYBIND-029 正常：type_ setter 写入 redis 后回读（D-42 回归）。"""
    config = rust.CheckpointerConfig()
    config.type_ = "redis"
    assert config.type_ == "redis"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_004",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_004(rust: Any) -> None:
    """PYBIND-029 正常：RunnerConfig 默认 distributed_mode 为 True。"""
    assert rust.RunnerConfig().distributed_mode is True


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_005",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_005(rust: Any) -> None:
    """PYBIND-029 正常：CheckpointerConfig.conf 默认空 dict。"""
    conf = rust.CheckpointerConfig().conf
    assert isinstance(conf, dict)
    assert conf == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_006",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_006(rust: Any) -> None:
    """PYBIND-029 正常：conf setter 写入 dict 后回读。"""
    config = rust.CheckpointerConfig()
    config.conf = {"a": 1}
    assert config.conf == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_007",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_007(rust: Any) -> None:
    """PYBIND-029 正常：构造时传 type_='redis' 回读为 redis。"""
    assert rust.CheckpointerConfig(type_="redis").type_ == "redis"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_008",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_008(rust: Any) -> None:
    """PYBIND-029 正常：RunnerConfig 接受 CheckpointerConfig 实例。"""
    config = rust.RunnerConfig(checkpointer_config=rust.CheckpointerConfig())
    assert isinstance(config, rust.RunnerConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_009",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_009(rust: Any) -> None:
    """PYBIND-029 正常：RunnerConfig(distributed_mode=False) 回读为 False。"""
    assert rust.RunnerConfig(distributed_mode=False).distributed_mode is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_010",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_010(rust: Any) -> None:
    """PYBIND-029 正常：type_ getter 返回 str。"""
    assert isinstance(rust.CheckpointerConfig().type_, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_011",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_011(rust: Any) -> None:
    """PYBIND-029 正常：conf setter 写入 {'k': 2} 后回读。"""
    config = rust.CheckpointerConfig()
    config.conf = {"k": 2}
    assert config.conf == {"k": 2}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_003",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_003(rust: Any) -> None:
    """PYBIND-029 异常：type_=int 抛 TypeError（文案含 type_）。"""
    with pytest.raises(TypeError, match="type_"):
        rust.CheckpointerConfig(type_=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_012",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_012(rust: Any) -> None:
    """PYBIND-029 异常：type_=None 抛 TypeError（文案含 type_）。"""
    with pytest.raises(TypeError, match="type_"):
        rust.CheckpointerConfig(type_=None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_013",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_013(rust: Any) -> None:
    """PYBIND-029 异常：distributed_mode='true' 抛 TypeError（文案含字段名）。"""
    with pytest.raises(TypeError, match="distributed_mode"):
        rust.RunnerConfig(distributed_mode="true")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_014",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_014(rust: Any) -> None:
    """PYBIND-029 异常：checkpointer_config=dict 抛 TypeError（文案含字段名）。"""
    with pytest.raises(TypeError, match="checkpointer_config"):
        rust.RunnerConfig(checkpointer_config={})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_017",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_017(rust: Any) -> None:
    """PYBIND-029 异常：checkpointer_config=int 抛 TypeError（文案含字段名）。"""
    with pytest.raises(TypeError, match="checkpointer_config"):
        rust.RunnerConfig(checkpointer_config=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_015",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_015(rust: Any) -> None:
    """PYBIND-029 边界：type_ 空串被接受。"""
    config = rust.CheckpointerConfig(type_="")
    assert isinstance(config, rust.CheckpointerConfig)
    assert config.type_ == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_016",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_016(rust: Any) -> None:
    """PYBIND-029 边界：conf 接受嵌套任意 dict。"""
    config = rust.CheckpointerConfig()
    config.conf = {"a": {"b": 1}}
    assert config.conf == {"a": {"b": 1}}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_029_018",
    testpoint_ref="TP-IF-029",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_029_018(rust: Any) -> None:
    """PYBIND-029 边界：RunnerConfig 位置参数 False 可构造。"""
    config = rust.RunnerConfig(False)
    assert isinstance(config, rust.RunnerConfig)
    assert config.distributed_mode is False


# ---------------------------------------------------------------------------
# TP-IF-030 Runner facade（L1）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_001",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_001(rust: Any) -> None:
    """PYBIND-030 正常：facade CheckpointerConfig(type='redis') 的 type 回读。"""
    checkpointer_config = _runner_module().CheckpointerConfig
    assert checkpointer_config(type="redis").type == "redis"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_003",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_003(rust: Any) -> None:
    """PYBIND-030 正常：facade CheckpointerConfig 默认 type 为 in_memory。"""
    assert _runner_module().CheckpointerConfig().type == "in_memory"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_004",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_004(rust: Any) -> None:
    """PYBIND-030 正常：facade CheckpointerConfig.type getter 返回 str。"""
    value = _runner_module().CheckpointerConfig().type
    assert isinstance(value, str)
    assert value == "in_memory"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_005",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_005(rust: Any) -> None:
    """PYBIND-030 正常：facade RunnerConfig() 可构造。"""
    runner_config = _runner_module().RunnerConfig
    assert isinstance(runner_config(), runner_config)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_006",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_006(rust: Any) -> None:
    """PYBIND-030 正常：facade Runner.resource_mgr 可访问且为 ResourceMgr。"""
    assert isinstance(_runner_module().Runner.resource_mgr, rust.ResourceMgr)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_007",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_007(rust: Any) -> None:
    """PYBIND-030 正常：facade Runner.start() 返回 awaitable coroutine。"""
    coroutine = _runner_module().Runner.start()
    try:
        assert inspect.isawaitable(coroutine)
    finally:
        coroutine.close()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_008",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_030_008(rust: Any) -> None:
    """PYBIND-030 正常：await facade Runner.start() 返回 None。"""
    assert await _runner_module().Runner.start() is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_009",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_009(rust: Any) -> None:
    """PYBIND-030 正常：facade CheckpointerConfig(conf={'a': 1}) 回读 conf。"""
    config = _runner_module().CheckpointerConfig(conf={"a": 1})
    assert config.conf == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_002",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_002(rust: Any) -> None:
    """PYBIND-030 异常：Runner.set_config(object()) 抛 AttributeError（文案含 _rust）。"""
    with pytest.raises(AttributeError, match="_rust"):
        _runner_module().Runner.set_config(object())


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_010",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_010(rust: Any) -> None:
    """PYBIND-030 异常：facade CheckpointerConfig(type=1) 抛 TypeError（文案含 type）。"""
    with pytest.raises(TypeError, match="type"):
        _runner_module().CheckpointerConfig(type=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_011",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_011(rust: Any) -> None:
    """PYBIND-030 异常：Runner.set_config(None) 抛 AttributeError（文案含 _rust）。"""
    with pytest.raises(AttributeError, match="_rust"):
        _runner_module().Runner.set_config(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_014",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_014(rust: Any) -> None:
    """PYBIND-030 异常：facade RunnerConfig(checkpointer_config=1) 抛 TypeError。"""
    with pytest.raises(TypeError, match="checkpointer_config"):
        _runner_module().RunnerConfig(checkpointer_config=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_012",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_030_012(rust: Any) -> None:
    """PYBIND-030 边界：facade type setter 写入 redis 后回读。"""
    config = _runner_module().CheckpointerConfig()
    config.type = "redis"
    assert config.type == "redis"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_030_013",
    testpoint_ref="TP-IF-030",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_030_013(rust: Any) -> None:
    """PYBIND-030 边界：await start() 两次均成功且返回 None。"""
    start = _runner_module().Runner.start
    first = await start()
    second = await start()
    assert first is None
    assert second is None


# ---------------------------------------------------------------------------
# TP-IF-031 BaseError / build_error
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_001",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_001(rust: Any) -> None:
    """PYBIND-031 正常：BaseError(StatusCode.ERROR) 可构造。"""
    errors = _errors_module()
    assert isinstance(errors.BaseError(rust.StatusCode.ERROR), errors.BaseError)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_002",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_002(rust: Any) -> None:
    """PYBIND-031 正常：msg/details/cause 显式传入后回读。"""
    errors = _errors_module()
    error = errors.BaseError(
        rust.StatusCode.PARAM_ERROR, msg="m", details={"d": 1}, cause=None
    )
    assert error.message == "m"
    assert error.details == {"d": 1}
    assert error.cause is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_003",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_003(rust: Any) -> None:
    """PYBIND-031 正常：to_dict 返回固定 6 键集合。"""
    errors = _errors_module()
    keys = set(errors.BaseError(rust.StatusCode.ERROR).to_dict())
    assert keys == {"code", "status", "message", "params", "raw_message", "details"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_004",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_004(rust: Any) -> None:
    """PYBIND-031 正常：to_dict 的 status 为成员名（D-41 回归）。"""
    errors = _errors_module()
    error = errors.BaseError(rust.StatusCode.TOOL_MCP_EXECUTION_ERROR)
    assert error.to_dict()["status"] == "TOOL_MCP_EXECUTION_ERROR"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_006",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_006(rust: Any) -> None:
    """PYBIND-031 正常：str 与 repr 均返回 str。"""
    errors = _errors_module()
    error = errors.BaseError(rust.StatusCode.ERROR)
    assert isinstance(str(error), str)
    assert isinstance(repr(error), str)
    assert repr(error).startswith("BaseError(")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_007",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_007(rust: Any) -> None:
    """PYBIND-031 正常：FrameworkError 的 recoverable 为 True。"""
    errors = _errors_module()
    assert errors.FrameworkError(rust.StatusCode.PARAM_ERROR).recoverable is True


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_008",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_008(rust: Any) -> None:
    """PYBIND-031 正常：工具类状态经 build_error 映射为 ExecutionError。"""
    errors = _errors_module()
    error = errors.build_error(rust.StatusCode.TOOL_MCP_EXECUTION_ERROR)
    assert isinstance(error, errors.ExecutionError)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_009",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_009(rust: Any) -> None:
    """PYBIND-031 正常：其余状态经 build_error 映射为 FrameworkError。"""
    errors = _errors_module()
    error = errors.build_error(rust.StatusCode.PARAM_ERROR)
    assert isinstance(error, errors.FrameworkError)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_012",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_012(rust: Any) -> None:
    """PYBIND-031 正常：status getter 返回 StatusCode 成员。"""
    error = _errors_module().BaseError(rust.StatusCode.ERROR)
    assert isinstance(error.status, rust.StatusCode)
    assert error.status.code == -1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_013",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_013(rust: Any) -> None:
    """PYBIND-031 正常：code getter 返回 int 错误码。"""
    error = _errors_module().BaseError(rust.StatusCode.ERROR)
    assert type(error.code) is int
    assert error.code == -1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_014",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_014(rust: Any) -> None:
    """PYBIND-031 正常：params getter 返回空 dict。"""
    assert _errors_module().BaseError(rust.StatusCode.ERROR).params == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_015",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_015(rust: Any) -> None:
    """PYBIND-031 正常：to_dict 含 message 键。"""
    assert "message" in _errors_module().BaseError(rust.StatusCode.ERROR).to_dict()


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_011",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_011(rust: Any) -> None:
    """PYBIND-031 异常：BaseError(123) 抛 AttributeError（文案含 code，known-gap）。"""
    with pytest.raises(AttributeError, match="code"):
        _errors_module().BaseError(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_016",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_016(rust: Any) -> None:
    """PYBIND-031 异常：BaseError() 缺 status 抛 TypeError。"""
    with pytest.raises(TypeError, match="status"):
        _errors_module().BaseError()


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_017",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_017(rust: Any) -> None:
    """PYBIND-031 异常：build_error(1) 抛 AttributeError（文案含 code，known-gap）。"""
    with pytest.raises(AttributeError, match="code"):
        _errors_module().build_error(1)


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_021",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_021(rust: Any) -> None:
    """PYBIND-031 异常：BaseError('x') 抛 AttributeError（文案含 code，known-gap）。"""
    with pytest.raises(AttributeError, match="code"):
        _errors_module().BaseError("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_005",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_005(rust: Any) -> None:
    """PYBIND-031 边界：int(status) 返回 int 错误码。"""
    error = _errors_module().BaseError(rust.StatusCode.ERROR)
    code = int(error.status)
    assert type(code) is int
    assert code == -1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_010",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_010(rust: Any) -> None:
    """PYBIND-031 边界：仅 2 个 StatusCode 成员注册消息模板。"""
    errors = _errors_module()
    assert len(errors._ERRMSG) == 2


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_018",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_018(rust: Any) -> None:
    """PYBIND-031 边界：details=None 时回读 None。"""
    assert _errors_module().BaseError(rust.StatusCode.ERROR, details=None).details is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_019",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_019(rust: Any) -> None:
    """PYBIND-031 边界：cause=None 时回读 None。"""
    assert _errors_module().BaseError(rust.StatusCode.ERROR, cause=None).cause is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_020",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_020(rust: Any) -> None:
    """PYBIND-031 边界：关键字参数进入 params。"""
    assert _errors_module().BaseError(rust.StatusCode.ERROR, a=1).params == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_031_022",
    testpoint_ref="TP-IF-031",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_031_022(rust: Any) -> None:
    """PYBIND-031 边界：to_dict 的 status 为 str。"""
    errors = _errors_module()
    status = errors.BaseError(rust.StatusCode.ERROR).to_dict()["status"]
    assert isinstance(status, str)


# ---------------------------------------------------------------------------
# TP-IF-032 Tool / LocalFunction
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_001",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_001(rust: Any) -> None:
    """PYBIND-032 异常：Tool 为抽象类，构造抛 TypeError（文案含 abstract）。"""
    tool_cls, _ = _tool_types()
    with pytest.raises(TypeError, match="abstract"):
        tool_cls(rust.ToolCard("t", "n", "d"))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_004",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_004(rust: Any) -> None:
    """PYBIND-032 正常：LocalFunction(card, func) 可构造。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert isinstance(instance, local_function)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_006",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_006(rust: Any) -> None:
    """PYBIND-032 正常：invoke 桥接同步 func 并返回其结果。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert await instance.invoke({"a": 1}) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_007",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_007(rust: Any) -> None:
    """PYBIND-032 正常：invoke 桥接异步 func 并返回其结果。"""
    _, local_function = _tool_types()

    async def echo(**kwargs: Any) -> Any:
        return kwargs

    instance = local_function(rust.ToolCard("t", "n", "d"), echo)
    assert await instance.invoke({"a": 1}) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_009",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_009(rust: Any) -> None:
    """PYBIND-032 正常：_rust_invoke 对 dict 输入返回归一 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    result = instance._rust_invoke({"a": 1})
    assert isinstance(result, dict)
    assert result == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_010",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_010(rust: Any) -> None:
    """PYBIND-032 正常：_rust_invoke 接受 JSON 字符串输入并返回 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    result = instance._rust_invoke('{"a": 1}')
    assert isinstance(result, dict)
    assert result == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_013",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_013(rust: Any) -> None:
    """PYBIND-032 正常：成功 func 的 _rust_invoke 结果 success 为 True。"""
    _, local_function = _tool_types()

    def succeed(**kwargs: Any) -> Any:
        return {"success": True, "data": kwargs}

    instance = local_function(rust.ToolCard("t", "n", "d"), succeed)
    assert instance._rust_invoke({"a": 1}).get("success") is True


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_014",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_014(rust: Any) -> None:
    """PYBIND-032 正常：invoke 返回值为 func 的计算结果。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert await instance.invoke({"a": 1}) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_015",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_015(rust: Any) -> None:
    """PYBIND-032 正常：invoke 支持多 kwargs。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert await instance.invoke({"a": 1, "b": 2}) == {"a": 1, "b": 2}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_016",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_016(rust: Any) -> None:
    """PYBIND-032 正常：invoke 空 dict 输入返回空 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert await instance.invoke({}) == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_017",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_017(rust: Any) -> None:
    """PYBIND-032 正常：card 属性回读构造时传入的卡片。"""
    _, local_function = _tool_types()
    card = rust.ToolCard("t", "n", "d")
    instance = local_function(card, lambda **kwargs: kwargs)
    assert (instance.card.id, instance.card.name) == ("t", "n")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_018",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_018(rust: Any) -> None:
    """PYBIND-032 正常：dict 输入经 _rust_invoke 返回 Python dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    result = instance._rust_invoke({"a": 1})
    assert isinstance(result, dict)
    assert result == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_019",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_019(rust: Any) -> None:
    """PYBIND-032 正常：成功结果含 success 键。"""
    _, local_function = _tool_types()

    def succeed(**kwargs: Any) -> Any:
        return {"success": True, "data": kwargs}

    instance = local_function(rust.ToolCard("t", "n", "d"), succeed)
    result = instance._rust_invoke({})
    assert "success" in result
    assert result["success"] is True


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_020",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_020(rust: Any) -> None:
    """PYBIND-032 正常：invoke 支持 unicode 入参。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert await instance.invoke({"q": "你好"}) == {"q": "你好"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_021",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_021(rust: Any) -> None:
    """PYBIND-032 正常：invoke 支持嵌套 dict 入参。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert await instance.invoke({"a": {"b": 1}}) == {"a": {"b": 1}}


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_002",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_002(rust: Any) -> None:
    """PYBIND-032 异常：Tool(None) 抛 TypeError（抽象类，known-gap）。"""
    tool_cls, _ = _tool_types()
    with pytest.raises(TypeError, match="abstract"):
        tool_cls(None)


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_003",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_003(rust: Any) -> None:
    """PYBIND-032 异常：Tool(空 id card) 抛 TypeError（抽象类，known-gap）。"""
    tool_cls, _ = _tool_types()
    with pytest.raises(TypeError, match="abstract"):
        tool_cls(rust.ToolCard("", "n", "d"))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_005",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_005(rust: Any) -> None:
    """PYBIND-032 异常：LocalFunction(card, None) 抛 ValueError（文案含 func）。"""
    _, local_function = _tool_types()
    with pytest.raises(ValueError, match="func"):
        local_function(rust.ToolCard("t", "n", "d"), None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_008",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_008(rust: Any) -> None:
    """PYBIND-032 异常：stream 不支持，消费迭代器抛 NotImplementedError。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    stream = instance.stream({})
    try:
        with pytest.raises(NotImplementedError, match="stream"):
            await anext(stream)
    finally:
        await stream.aclose()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_022",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_022(rust: Any) -> None:
    """PYBIND-032 异常：LocalFunction(card) 缺 func 抛 TypeError。"""
    _, local_function = _tool_types()
    with pytest.raises(TypeError, match="func"):
        local_function(rust.ToolCard("t", "n", "d"))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_023",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_023(rust: Any) -> None:
    """PYBIND-032 异常：LocalFunction() 缺 card 抛 TypeError。"""
    _, local_function = _tool_types()
    with pytest.raises(TypeError, match="card"):
        local_function()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_027",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_027(rust: Any) -> None:
    """PYBIND-032 异常：func 抛出的 ValueError 经 invoke 透传。"""
    _, local_function = _tool_types()

    def boom(**kwargs: Any) -> Any:
        raise ValueError("boom")

    instance = local_function(rust.ToolCard("t", "n", "d"), boom)
    with pytest.raises(ValueError, match="boom"):
        await instance.invoke({})


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_030",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_030(rust: Any) -> None:
    """PYBIND-032 known-gap：func 非 callable 被接受。"""
    _, local_function = _tool_types()
    lf = local_function(rust.ToolCard("t", "n", "d"), 123)
    assert isinstance(lf, local_function)
    assert getattr(lf, "_func", None) == 123


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_011",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_011(rust: Any) -> None:
    """PYBIND-032 边界：非 dict/JSON 输入归一为含 _raw 的 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    result = instance._rust_invoke(123)
    assert isinstance(result, dict)
    assert result["_raw"] == 123


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_012",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_032_012(rust: Any) -> None:
    """PYBIND-032 边界：func 抛异常时 _rust_invoke 返回失败 dict（D-29 known-gap）。"""
    _, local_function = _tool_types()

    def boom(**kwargs: Any) -> Any:
        raise ValueError("boom")

    instance = local_function(rust.ToolCard("t", "n", "d"), boom)
    result = instance._rust_invoke({})
    assert isinstance(result, dict)
    assert result.get("success") is False
    assert "error" in result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_024",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_024(rust: Any) -> None:
    """PYBIND-032 边界：None 输入返回含 _raw 的 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    result = instance._rust_invoke(None)
    assert isinstance(result, dict)
    assert result["_raw"] is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_025",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_025(rust: Any) -> None:
    """PYBIND-032 边界：list 输入返回含 _raw 的 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    result = instance._rust_invoke([1])
    assert isinstance(result, dict)
    assert result["_raw"] == [1]


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_026",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_032_026(rust: Any) -> None:
    """PYBIND-032 边界：invoke 空输入被接受并返回空 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    assert await instance.invoke({}) == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_028",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_028(rust: Any) -> None:
    """PYBIND-032 边界：bytes 输入返回含 _raw 的 dict。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda **kwargs: kwargs)
    result = instance._rust_invoke(b"x")
    assert isinstance(result, dict)
    assert result["_raw"] == b"x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_032_029",
    testpoint_ref="TP-IF-032",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_032_029(rust: Any) -> None:
    """PYBIND-032 边界：无参 lambda 作为 func 可构造 LocalFunction。"""
    _, local_function = _tool_types()
    instance = local_function(rust.ToolCard("t", "n", "d"), lambda: 1)
    assert isinstance(instance, local_function)
