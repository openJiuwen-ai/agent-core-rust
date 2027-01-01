"""Python/PyO3 绑定面 S22 批次：TP-IF-052（v2.3 257 + 必填缺失，共 26 条）。

用例源：``openspec/tests/testcases/interface/pybind_surface_testcase.yaml``
（TC_IF_PYBIND_SURFACE_052_001~026）。

判定口径：参数取值约定-v2.3 §0——257 字节为异常取值、必填字段缺失为异常，
异常直接失败。按契约生成断言，不因当前实现接受非法值而弱化。

每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc``
保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` 夹具；``sys_op`` 为本文件局部夹具，
用于 ``execute_code`` 用例。本文件不修改 conftest/harness/pytest.ini，
也不引入三方依赖。
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

# v2.3 约定：257 字节为异常取值。
LEN_257 = "a" * 257


@pytest.fixture()
def sys_op(tmp_path: Path, rust: Any) -> Any:
    """注册并取回 LOCAL 模式的 SysOperation，工作目录为用例私有临时目录。"""
    card = rust.SysOperationCard(
        mode=rust.OperationMode.LOCAL,
        work_config=rust.LocalWorkConfig(work_dir=str(tmp_path)),
    )
    assert rust.Runner.resource_mgr.add_sys_operation(card) == (
        f"registered_sysop_{card.id}"
    )
    operation = rust.Runner.resource_mgr.get_sys_operation(card.id)
    assert operation is not None
    return operation


# ---------------------------------------------------------------------------
# TP-IF-052 S22 v2.3 257（字符串长度 257 预期失败）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_001",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_001(rust: Any) -> None:
    """PYBIND-052 异常：BaseCard.description 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.BaseCard(description=LEN_257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_002",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_002(rust: Any) -> None:
    """PYBIND-052 异常：AgentCard.id 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.AgentCard(LEN_257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_003",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_003(rust: Any) -> None:
    """PYBIND-052 异常：AgentCard.name 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.AgentCard("a", name=LEN_257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_004",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_004(rust: Any) -> None:
    """PYBIND-052 异常：AgentCard.description 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.AgentCard("a", description=LEN_257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_005",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_005(rust: Any) -> None:
    """PYBIND-052 异常：ToolCard.id 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.ToolCard(LEN_257, "n", "d")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_006",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_006(rust: Any) -> None:
    """PYBIND-052 异常：ToolCard.name 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.ToolCard("t", LEN_257, "d")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_007",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_007(rust: Any) -> None:
    """PYBIND-052 异常：ToolCard.description 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.ToolCard("t", "n", LEN_257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_008",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_008(rust: Any) -> None:
    """PYBIND-052 异常：ModelRequestConfig.model 257 字节预期失败。"""
    with pytest.raises(ValueError, match="257"):
        rust.ModelRequestConfig(LEN_257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_009",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_052_009(sys_op: Any) -> None:
    """PYBIND-052 异常：execute_code language 257 字节按不支持语言返回 199000。"""
    result = await sys_op.code().execute_code("print(1)", language=LEN_257)
    assert result.code == 199000, f"expected code=199000, got {result.code}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_010",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_010(rust: Any) -> None:
    """PYBIND-052 异常：McpServerConfig.server_name 257 字节预期失败。"""
    from pydantic import ValidationError

    from openjiuwenrust.core.foundation.tool.mcp.client.sse_client import (
        McpServerConfig,
    )

    with pytest.raises(ValidationError, match="server_name"):
        McpServerConfig(server_name=LEN_257, server_path="/x")


# ---------------------------------------------------------------------------
# TP-IF-052 S22 v2.3 必填缺失
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_011",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_011(rust: Any) -> None:
    """PYBIND-052 异常：ToolCard 缺必填 name，抛 TypeError。"""
    with pytest.raises(TypeError, match="name"):
        rust.ToolCard("t")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_012",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_012(rust: Any) -> None:
    """PYBIND-052 异常：ModelClientConfig 缺必填 client_provider，抛 TypeError。"""
    with pytest.raises(TypeError, match="client_provider"):
        rust.ModelClientConfig()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_013",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_013(rust: Any) -> None:
    """PYBIND-052 异常：ModelClientConfig 缺必填 api_base，抛 TypeError。"""
    with pytest.raises(TypeError, match="api_base"):
        rust.ModelClientConfig("p", "k")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_014",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_014(rust: Any) -> None:
    """PYBIND-052 异常：OutputSchema 缺必填 type_，抛 TypeError。"""
    with pytest.raises(TypeError, match="type_"):
        rust.OutputSchema()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_015",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_015(rust: Any) -> None:
    """PYBIND-052 异常：OutputSchema 缺必填 index，抛 TypeError。"""
    with pytest.raises(TypeError, match="index"):
        rust.OutputSchema("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_016",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_016(rust: Any) -> None:
    """PYBIND-052 异常：ReActAgent 缺必填 card，抛 TypeError。"""
    with pytest.raises(TypeError, match="card"):
        rust.ReActAgent()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_017",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_017(rust: Any) -> None:
    """PYBIND-052 异常：McpClient 配置 JSON 缺 server_id，抛 RuntimeError。"""
    config = (
        '{"server_name":"s","server_path":"p",'
        '"client_type":"stdio","params":{}}'
    )
    with pytest.raises(RuntimeError, match="server_id"):
        rust.McpClient(config)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_018",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_018(rust: Any) -> None:
    """PYBIND-052 异常：McpClient 配置 JSON 缺 server_name，抛 RuntimeError。"""
    config = (
        '{"server_id":"s","server_path":"p",'
        '"client_type":"stdio","params":{}}'
    )
    with pytest.raises(RuntimeError, match="server_name"):
        rust.McpClient(config)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_019",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_019(rust: Any) -> None:
    """PYBIND-052 异常：A2aServer 缺必填 agent_card_json，抛 TypeError。"""
    with pytest.raises(TypeError, match="agent_card_json"):
        rust.A2aServer()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_020",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_020(rust: Any) -> None:
    """PYBIND-052 异常：A2aServer 缺必填 config_json，抛 TypeError。"""
    card_json = '{"name":"n","description":"d","endpoint":"http://127.0.0.1:1"}'
    with pytest.raises(TypeError, match="config_json"):
        rust.A2aServer(card_json)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_021",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_021(rust: Any) -> None:
    """PYBIND-052 异常：CallbackTool 缺必填 callback，抛 TypeError。"""
    with pytest.raises(TypeError, match="callback"):
        rust.CallbackTool(rust.ToolCard("t", "t", "d"))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_022",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_022(rust: Any) -> None:
    """PYBIND-052 异常：抽象类 Tool 不可直接实例化，抛 TypeError。"""
    from openjiuwenrust.core.foundation.tool.base import Tool

    with pytest.raises(TypeError, match="abstract"):
        Tool()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_023",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_023(rust: Any) -> None:
    """PYBIND-052 异常：A2ATransformer.to_a2a_request 缺必填 payload，抛 TypeError。"""
    from openjiuwenrust.extensions.a2a import A2ATransformer

    with pytest.raises(TypeError, match="payload"):
        A2ATransformer.to_a2a_request()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_024",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_024(rust: Any) -> None:
    """PYBIND-052 异常：A2ATransformer.from_a2a_request 缺必填 request，抛 TypeError。"""
    from openjiuwenrust.extensions.a2a import A2ATransformer

    with pytest.raises(TypeError, match="request"):
        A2ATransformer.from_a2a_request()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_025",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_025(rust: Any) -> None:
    """PYBIND-052 异常：A2ATransformer.to_a2a_part 缺必填 part，抛 TypeError。"""
    from openjiuwenrust.extensions.a2a import A2ATransformer

    with pytest.raises(TypeError, match="part"):
        A2ATransformer.to_a2a_part()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_052_026",
    testpoint_ref="TP-IF-052",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_052_026(rust: Any) -> None:
    """PYBIND-052 异常：A2ATransformer.from_a2a_response 缺必填 response，抛 TypeError。"""
    from openjiuwenrust.extensions.a2a import A2ATransformer

    with pytest.raises(TypeError, match="response"):
        A2ATransformer.from_a2a_response()
