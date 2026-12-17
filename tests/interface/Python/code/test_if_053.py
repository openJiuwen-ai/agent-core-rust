"""TP-IF-053: v2.3 必填空值/类型补充（required empty/type）。

用例源：openspec/tests/testcases/interface/pybind_surface_testcase.yaml
（TC_IF_PYBIND_SURFACE_053_001~018）。

判定口径：参数取值约定-v2.3 §0——必选参数 `""`/null/缺失、空集合、
类型错均属异常，用例预期失败；实现放行即用例失败（缺陷），不改为 known-gap。
"""
from __future__ import annotations

import json
from typing import Any

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"
CFG = '{"host":"127.0.0.1","port":0}'


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_001", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_001(rust: Any) -> None:
    """必填空串-ToolCard.id。"""
    with pytest.raises(ValueError, match="id"):
        rust.ToolCard("", "n", "d")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_002", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_002(rust: Any) -> None:
    """必填空串-ToolCard.name。"""
    with pytest.raises(ValueError, match="name"):
        rust.ToolCard("t", "", "d")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_003", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_003(rust: Any) -> None:
    """必填空串-ToolCard.description。"""
    with pytest.raises(ValueError, match="description"):
        rust.ToolCard("t", "n", "")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_004", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_004(rust: Any) -> None:
    """必填空串-ModelClientConfig.client_provider。"""
    with pytest.raises(ValueError, match="client_provider"):
        rust.ModelClientConfig("", "k", "u")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_005", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_005(rust: Any) -> None:
    """必填空串-ModelClientConfig.api_key。"""
    with pytest.raises(ValueError, match="api_key"):
        rust.ModelClientConfig("p", "", "u")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_006", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_006(rust: Any) -> None:
    """必填空串-ModelClientConfig.api_base。"""
    with pytest.raises(ValueError, match="api_base"):
        rust.ModelClientConfig("p", "k", "")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_007", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_007(rust: Any) -> None:
    """必填空串-ModelRequestConfig.model。"""
    with pytest.raises(ValueError, match="model"):
        rust.ModelRequestConfig("")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_008", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_008(rust: Any) -> None:
    """必填空串-OutputSchema.type_。"""
    with pytest.raises(ValueError, match="type_"):
        rust.OutputSchema("", 0, {})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_009", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_009(rust: Any) -> None:
    """必填空集合-OutputSchema.payload。"""
    with pytest.raises(ValueError, match="payload"):
        rust.OutputSchema("x", 0, {})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_010", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_010(rust: Any) -> None:
    """必填空串-McpServerConfig.server_name。"""
    from pydantic import ValidationError

    from openjiuwenrust.core.foundation.tool.mcp.client.sse_client import McpServerConfig

    with pytest.raises(ValidationError, match="server_name"):
        McpServerConfig(server_name="", server_path="/x")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_011", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_011(rust: Any) -> None:
    """必填空串-McpServerConfig.server_path。"""
    from pydantic import ValidationError

    from openjiuwenrust.core.foundation.tool.mcp.client.sse_client import McpServerConfig

    with pytest.raises(ValidationError, match="server_path"):
        McpServerConfig(server_name="s", server_path="")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_012", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_012(rust: Any) -> None:
    """必填空串-McpClient.server_id。"""
    with pytest.raises(RuntimeError, match="server_id"):
        rust.McpClient(json.dumps({"server_id": "", "server_name": "n", "server_path": "p"}))


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_013", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_013(rust: Any) -> None:
    """必填空串-McpClient.server_name。"""
    with pytest.raises(RuntimeError, match="server_name"):
        rust.McpClient(json.dumps({"server_id": "s", "server_name": "", "server_path": "p"}))


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_014", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_014(rust: Any) -> None:
    """必填空串-McpClient.server_path。"""
    with pytest.raises(RuntimeError, match="server_path"):
        rust.McpClient(json.dumps({"server_id": "s", "server_name": "n", "server_path": ""}))


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_015", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_015(rust: Any) -> None:
    """必填空集合-configure_prompt_template。"""
    with pytest.raises(ValueError, match="template"):
        rust.ReActAgentConfig().configure_prompt_template([])


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_016", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_016(rust: Any) -> None:
    """必填类型错-LocalFunction.func 非 callable。"""
    from openjiuwenrust.core.foundation.tool.function.function import LocalFunction

    with pytest.raises(TypeError, match="callable"):
        LocalFunction(rust.ToolCard("t", "t", "d"), 123)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_017", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_017(rust: Any) -> None:
    """必填空串-McpClient.config_json。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.McpClient("")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_053_018", testpoint_ref="TP-IF-053", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_053_018(rust: Any) -> None:
    """必填空串-A2aServer.agent_card_json。"""
    with pytest.raises(RuntimeError, match="parse agent card json"):
        rust.A2aServer("", CFG, invoke_handler=lambda x: x)
